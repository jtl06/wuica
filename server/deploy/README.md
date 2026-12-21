# Deploying the wuica API (api.wuica.jacen.li)

Target: the VM `wuica-api`, Ubuntu 26.04 aarch64, 2 OCPU / 12 GB. The server (`server/`) listens on `127.0.0.1:8787`
only. A Cloudflare tunnel (`cloudflared`) connects out to Cloudflare and serves `https://api.wuica.jacen.li`. No inbound
port needs to be open, and the firewall can stay closed except for SSH.

Files in this directory:

- `wuica-api.service`: the systemd unit. It runs as the unprivileged user `wuica`, with `NoNewPrivileges`,
  `ProtectSystem=strict`, `MemoryMax=7G`, no network except localhost, and 2 workers.
- `cloudflared.yml`: the tunnel configuration (`/etc/cloudflared/config.yml`).
- `cloudflared-hardening.conf`, `52wuica-unattended`, `50-wuica-sshd.conf`: the host's hardening (step 6).

Layout on the VM:

```
/opt/node/                 Node.js (official tarball)
/opt/wuica/packages/wuica  the npm package: lib/, bin/, dist/ (both WebAssembly modules and the tables, brotli)
/opt/wuica/server          the server: lib/, bin/, deploy/, node_modules/ (node_modules/wuica -> ../../packages/wuica)
/opt/wuica.old-<epoch>     the installs before, kept by each update (never deleted by scripts/release.sh)
```

Everything under `/opt` is owned by root and read-only for the service. The server writes nothing to disk. Its log is
one JSON line per request on stdout (journald). The log never contains the submitted code.

## 1. Build the bundle (on the Mac, in the repository)

The VM has node (Ubuntu's package) but no npm, so the server's dependencies are installed on the Mac, into a staged copy
of the bundle's files (there are no native modules), and packed with them. `scripts/release.sh` does this (its steps
`package` and `bundle`) and checks the tarball; by hand:

```sh
export PATH=$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH
./build-wasm.sh                      # target/wasm32-unknown-unknown/release/wuica_wasm.wasm
(cd packages/wuica && ./build.sh)    # packages/wuica/dist: the modules and data/, brotli-compressed
(cd packages/wuica && npm ci && npm test)
(cd server && npm ci && npm test)

stage=$(mktemp -d)
mkdir -p $stage/packages/wuica $stage/server
cp -R packages/wuica/{package.json,package-lock.json,lib,bin,dist,index.d.ts,LICENSE,licenses,README.md} $stage/packages/wuica/
cp -R server/{package.json,package-lock.json,lib,bin,deploy} $stage/server/
# the production dependencies; the package (file:../packages/wuica) becomes node_modules/wuica -> ../../packages/wuica
(cd $stage/server && npm ci --omit=dev --ignore-scripts)
# without these, macOS tar adds extended attributes (which GNU tar warns about) and ._* files
(cd $stage && COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata -czf /tmp/wuica-api.tgz packages server)
node scripts/release-tools.mjs verify-bundle /tmp/wuica-api.tgz --version VERSION --tables 16
scp /tmp/wuica-api.tgz wuica-api:/tmp/
```

`verify-bundle` checks the tarball: only those files, no `._*` entries or extended attributes, the link
`server/node_modules/wuica`, the version in both packages, every dependency of the server's lock file, and every file of
`dist/manifest.json` (size and sha256 after brotli), with the number of tables. `build.sh` needs `data/` (the tables exported
from uiCA) and `assembler/dist/wuica_asm.wasm`. In a worktree, `data` can be a symlink to `data/` in the main checkout.

## 2. Install Node.js (on the VM)

Use Node 22 or later. These commands download the current Node 24 LTS for linux-arm64 from nodejs.org, check its SHA-256
and install it:

```sh
NODE_MAJOR=24
base=https://nodejs.org/dist/latest-v${NODE_MAJOR}.x
cd /tmp
file=$(curl -fsSL "$base/SHASUMS256.txt" | awk '/linux-arm64\.tar\.xz$/ {print $2}')
curl -fsSLO "$base/$file"
curl -fsSL "$base/SHASUMS256.txt" | grep " $file\$" | sha256sum -c -
sudo mkdir -p /opt/node
sudo tar -xJf "$file" -C /opt/node --strip-components=1
/opt/node/bin/node --version
```

Ubuntu 26.04's own `nodejs` package (22.22) also works, and is what the VM uses (security updates through apt). With it,
change `ExecStart` in the unit to `/usr/bin/node` (and use `/usr/bin/node` below). Neither needs npm on the VM: the bundle
comes with its dependencies (step 1).

## 3. Install the server

```sh
sudo useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin wuica
sudo mkdir -p /opt/wuica
sudo tar -xzf /tmp/wuica-api.tgz -C /opt/wuica
sudo chown -R root:root /opt/wuica
sudo chmod -R a+rX /opt/wuica

# smoke test as the service user (Ctrl-C to stop)
sudo -u wuica env WUICA_WORKERS=2 /opt/node/bin/node /opt/wuica/server/bin/wuica-server.js &
sleep 2; curl -s 127.0.0.1:8787/healthz; echo
curl -s -X POST 127.0.0.1:8787/api/analyze/SKL -H 'Accept: text/plain' -d '{"hex":"4801d84801c349ffcf75f5"}' | head -3
kill %1
```

## 4. Enable the service

```sh
sudo cp /opt/wuica/server/deploy/wuica-api.service /etc/systemd/system/
sudo systemd-analyze verify /etc/systemd/system/wuica-api.service
sudo systemctl daemon-reload
sudo systemctl enable --now wuica-api
systemctl status wuica-api --no-pager
curl -s 127.0.0.1:8787/healthz; echo
journalctl -u wuica-api -f                 # one JSON line per request
```

Settings are environment variables in the unit (`WUICA_*`, listed with their defaults in `server/lib/config.js`). After
changing them, run `sudo systemctl daemon-reload && sudo systemctl restart wuica-api`. A restart is graceful: the server
stops accepting new requests, finishes the running requests (up to 15 s), then exits.

## 5. Create the Cloudflare tunnel

Install `cloudflared` from Cloudflare's apt repository. It provides arm64 packages.

```sh
sudo mkdir -p --mode=0755 /usr/share/keyrings
curl -fsSL https://pkg.cloudflare.com/cloudflare-main.gpg | sudo tee /usr/share/keyrings/cloudflare-main.gpg > /dev/null
echo 'deb [signed-by=/usr/share/keyrings/cloudflare-main.gpg] https://pkg.cloudflare.com/cloudflared any main' \
  | sudo tee /etc/apt/sources.list.d/cloudflared.list
sudo apt-get update && sudo apt-get install -y cloudflared
cloudflared --version
```

Create the tunnel and route the DNS name to it:

```sh
cloudflared tunnel login                         # opens a URL: authorize the zone jacen.li; writes ~/.cloudflared/cert.pem
cloudflared tunnel create wuica-api              # prints the tunnel id; writes ~/.cloudflared/<TUNNEL_ID>.json
cloudflared tunnel route dns wuica-api api.wuica.jacen.li   # CNAME api.wuica -> <TUNNEL_ID>.cfargotunnel.com

TUNNEL_ID=$(cloudflared tunnel list -o json | /opt/node/bin/node -e 'let s="";process.stdin.on("data",d=>s+=d).on("end",()=>console.log(JSON.parse(s).find(t=>t.name==="wuica-api").id))')
sudo mkdir -p /etc/cloudflared
sudo cp ~/.cloudflared/$TUNNEL_ID.json /etc/cloudflared/
sed "s/TUNNEL_ID/$TUNNEL_ID/g" /opt/wuica/server/deploy/cloudflared.yml | sudo tee /etc/cloudflared/config.yml > /dev/null
sudo cloudflared --config /etc/cloudflared/config.yml tunnel ingress validate
sudo cloudflared service install                 # systemd unit cloudflared.service, reads /etc/cloudflared/config.yml
sudo systemctl enable --now cloudflared
rm ~/.cloudflared/cert.pem                       # only needed to create tunnels and routes
```

Check from anywhere:

```sh
curl -s https://api.wuica.jacen.li/healthz
curl -s 'https://api.wuica.jacen.li/api/archs?fields=id,name'
curl -s -X POST https://api.wuica.jacen.li/api/analyze/SKL -d '{"source":"loop: add rax, [rsi]\n add rsi, 8\n dec rcx\n jnz loop"}'
claude mcp add --transport http wuica https://api.wuica.jacen.li/mcp
```

**TLS:** the Universal SSL certificate covers only `jacen.li` and `*.jacen.li`, not a name two levels deep. The zone
also has a certificate for `wuica.jacen.li` and `*.wuica.jacen.li`, which covers `api.wuica.jacen.li`. Check with
`cf ssl certificate-packs list -z jacen.li` before using another name.

## 6. Harden the host

The server is restricted by its unit. These steps cover the rest of the VM: the kernel, the tunnel client (the only
process with the network and a secret) and ssh. Applied on 2026-12-20.

```sh
# security updates reboot the VM when they need it (a kernel, libc), at 09:00 UTC, and cloudflared is updated with them
sudo install -m 644 /opt/wuica/server/deploy/52wuica-unattended /etc/apt/apt.conf.d/52wuica-unattended
apt-config dump | grep -E 'Automatic-Reboot|Origins-Pattern'
sudo unattended-upgrade --dry-run -d | grep -E 'Allowed origins|will be upgraded'

# the tunnel client as its own user, restricted like the server; its credentials file readable by that user only
sudo useradd --system --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin cloudflared
sudo chown root:cloudflared /etc/cloudflared/*.json && sudo chmod 640 /etc/cloudflared/*.json
sudo install -D -m 644 /opt/wuica/server/deploy/cloudflared-hardening.conf /etc/systemd/system/cloudflared.service.d/hardening.conf
sudo systemctl daemon-reload && sudo systemctl restart cloudflared
curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:20241/ready      # 200: connected to Cloudflare
ps -o user= -p "$(systemctl show cloudflared -p MainPID --value)"           # cloudflared

# nothing here uses NFS: no port mapper
sudo systemctl disable --now rpcbind.socket rpcbind.service && sudo systemctl mask rpcbind.socket rpcbind.service

# no root login over ssh (keys only already); test a new login as ubuntu before closing this one
sudo install -m 644 /opt/wuica/server/deploy/50-wuica-sshd.conf /etc/ssh/sshd_config.d/50-wuica.conf
sudo sshd -t && sudo systemctl reload ssh && sudo sshd -T | grep permitrootlogin
```

To undo: delete the file of that step (and `sudo systemctl daemon-reload && sudo systemctl restart cloudflared` with
`sudo chown root:root /etc/cloudflared/*.json && sudo chmod 600 /etc/cloudflared/*.json` for the tunnel client;
`sudo systemctl unmask rpcbind.socket rpcbind.service` for the port mapper). The tunnel client does not need
`IPAddressDeny`: it must reach Cloudflare. An update of `cloudflared` restarts it (needrestart), a few seconds without the
API. Port 22 is still open to the internet on the VM; the cloud network's security list is where to limit it.

## How it was deployed (2026-11-23)

The steps above, with these differences:

- Node.js is Ubuntu's `nodejs` package (22.22, security updates through apt), so `ExecStart` is `/usr/bin/node`.
- The bundle was packed with `COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata`, because macOS tar otherwise adds
  `._*` files. `npm ci --omit=dev --ignore-scripts` was run on the Mac before packing (there are no native modules).
- The tunnel was created without `cloudflared tunnel login`, using `cf tunnels create --name wuica-api --config-source local
  --tunnel-secret <32 random bytes, base64>`. The credentials file `/etc/cloudflared/<TUNNEL_ID>.json`
  (`{"AccountTag", "TunnelSecret", "TunnelID"}`, mode 0600) was written from that command's output. The DNS record is a
  proxied CNAME `api.wuica.jacen.li` → `<TUNNEL_ID>.cfargotunnel.com`, made with
  `cf dns records create -z jacen.li --body ...`.
- These were checked from outside: `/healthz`, `/api/archs`, analyze, MCP `tools/list`. A burst of POSTs from one address
  gets 429 after about 60 requests while another address still gets 200 (the limit is per client IP).

## Client IP and rate limit

Cloudflare sets `CF-Connecting-IP`, and cloudflared passes it on. The server keys its per-IP token bucket on that header
(`WUICA_TRUST_CF_HEADER=1`, the default). It may trust the header because only cloudflared can reach `127.0.0.1:8787`.
The defaults are a burst of 60 requests, then 120 per minute. A compare costs 3 tokens. A Cloudflare WAF rate-limiting
rule can be added in front as a second layer.

## Updating

`scripts/release.sh VERSION` (or `--api-only`) updates the server as part of a release (docs/PORTING.md, "Releases"):
it builds and checks the bundle (step 1), unpacks it on the Mac and runs it there on a free port with
`scripts/smoke-live.sh VERSION --no-site --api http://127.0.0.1:PORT`, and then runs `scripts/release-vm.sh` on the VM
over ssh (`ssh wuica-api bash -s -- COMMAND ... < scripts/release-vm.sh`). `--dry-run` runs only its `check` (it reads
only) and prints the rest (`bash scripts/release-vm.sh --print install|switch ...` shows the commands). The steps, which
are also the procedure by hand (with `/usr/bin/node`, which the unit's `ExecStart` uses):

```sh
# on the Mac: the bundle of step 1, and its sha256
scp /tmp/wuica-api.tgz wuica-api:/tmp/wuica-api-VERSION.tgz

# on the VM (release-vm.sh install): unpack next to the running install, test it once on a spare port
echo 'SHA256  /tmp/wuica-api-VERSION.tgz' | sha256sum -c -
sudo mkdir /opt/wuica.new                     # (refused if it exists: a run before left it; look, then sudo rm -rf it)
sudo tar -xzf /tmp/wuica-api-VERSION.tgz -C /opt/wuica.new
sudo chown -R root:root /opt/wuica.new
sudo chmod -R a+rX /opt/wuica.new
sudo -u wuica env WUICA_HOST=127.0.0.1 WUICA_PORT=18787 WUICA_WORKERS=1 /usr/bin/node /opt/wuica.new/server/bin/wuica-server.js &
curl -s 127.0.0.1:18787/healthz; echo
curl -s 127.0.0.1:18787/api/version; echo     # wuica and server: VERSION
curl -s -X POST 127.0.0.1:18787/api/analyze/SKL -d '{"hex":"4801d84801c349ffcf75f5"}' | head -c 200; echo   # code 0, tp 2
sudo kill <the node process of the test>      # pgrep -u wuica -f '/opt/wuica.new/server/bin/wuica-server.js'

# on the VM (release-vm.sh switch): the switch; the old install stays as /opt/wuica.old-<epoch>
ts=$(date +%s)
sudo mv /opt/wuica /opt/wuica.old-$ts && sudo mv /opt/wuica.new /opt/wuica
sudo systemctl restart wuica-api
curl -s 127.0.0.1:8787/healthz; echo; curl -s 127.0.0.1:8787/api/version; echo

# from anywhere
curl -s https://api.wuica.jacen.li/api/version; echo
scripts/smoke-live.sh VERSION                 # on the Mac, in the repository
```

Back to the install before (the script prints this with the right epoch when a step after the switch fails):

```sh
sudo mv /opt/wuica /opt/wuica.failed-$(date +%s) && sudo mv /opt/wuica.old-<epoch> /opt/wuica && sudo systemctl restart wuica-api
```

The unit is not touched by an update; a change to `wuica-api.service` is installed by hand as in step 4. Old installs
(`/opt/wuica.old*`, about 32 MB each) are not deleted by the script; remove the ones no longer needed by hand.
