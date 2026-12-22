# Real loops, third set

`real_loops3.jsonl.gz`: 1895 hot loops from 149 open-source libraries (C, C++ and Rust), with their machine code and their measured cycles
per iteration on three machines. `crates/wuica/tests/accuracy_gate.rs` scores the prototype models on them.

| | Libraries | Loops | ZEN3 | ADL-P | ICX |
|---|---:|---:|---:|---:|---:|
| development | 72 | 909 | 791 | 719 | 825 |
| held out | 77 | 986 | 816 | 768 | 912 |

- **Loops:** each is the innermost loop that holds at least 90 % of the instructions of a library function while it runs on data in the
  L1 cache, as gcc 15, clang 22 or rustc 1.100 compiled it (the header's `configs`). At most two per function and 15 per library.
- **Cycles:** the difference between two input sizes over the difference in iterations, measured in nine separate processes per CPU
  (three run a program's kernels one after the other, in the driver's order, backwards and shuffled; six run one kernel each).
  - One process measures seven sizes in seven rounds, with the buffers filled again before each kernel and `VZEROUPPER` before each call.
  - Its value is the median over the rounds for one pair of sizes, with which at least half of the other pairs agree within 2 % plus
    3 cycles per call. The shorter call executes at least 1,024 instructions, two times the largest reorder buffer; 139 loops are too
    short for that on at least one CPU and use shorter calls too.
  - The reference is the median of the nine values. A CPU has none if fewer than seven of the nine lie within 5 % of the median, or if
    the sizes disagree in five or more.
- **Measured again on 2026-12-22.** The rule above was written down before the full run. One choice came later: no `LFENCE` between the
  calls, because the values repeat better without it. No prediction was looked at. Before, a value was the minimum of seven differences in
  one process, which is 0.4 to 0.8 % too low on average; some calls were too short for a steady state, and a kernel could leave the
  upper halves of the vector registers dirty for the next one. Of the 4,873 values 42 went (14 of the development half, 28
  held out), and with them two loops, one of each half. Of the 4,831 others, 276 changed by more than 2 %, 60 by more than 5 % and 15 by
  more than 10 %. Loops, names, machine code and split are the same.
- **Two speeds:** some loops run at one of two speeds, for example depending on the stack's address. Their value is the more frequent one,
  if at least seven of nine processes saw it.
- **Split:** by library, fixed before any prediction: in each domain, the first half of the libraries by the SHA-256 of their name is held
  out. Models are developed on the other half. The held-out half scores a finished model, as shares only.
- **Format:** the first line is the header (options, machines, configurations, and each library's repository, commit, license and files);
  then one loop per line: `name` (library.configuration.kernel), `function`, `hex`, `alignmentOffset` and `cycles` per CPU
  (a CPU without a value is left out).

The machine code is compiled from the libraries' sources and stays under their licenses: `real_loops3.licenses.txt.gz` has the texts and
notices.

| Library | Domain | Split | License | Commit | Loops |
|---|---|---|---|---|---:|
| [a5hash](https://github.com/avaneev/a5hash) | hashing | dev | MIT | `10492dbe8c34` | 8 |
| [ada URL parser](https://github.com/ada-url/ada) | parsing, formatting and transcoding | dev | Apache-2.0 OR MIT | `e3d523e039fd` | 15 |
| [Adiantum benchmark](https://github.com/google/adiantum) | cryptography | dev | MIT | `4feeb5aada81` | 9 |
| [Annoy](https://github.com/spotify/annoy) | machine-learning inference kernels | dev | Apache-2.0 | `379f744667ab` | 15 |
| [AOCL-LibMem](https://github.com/amd/aocl-libmem) | string, memory and text search | held out | BSD-3-Clause | `e56ca95bcd31` | 14 |
| [Apache Portable Runtime](https://github.com/apache/apr) | parsing, formatting and transcoding | held out | Apache-2.0 | `fbf142cecabc` | 14 |
| [AquaHash](https://github.com/jandrewrogers/AquaHash) | hashing | held out | Apache-2.0 | `192aba878dc0` | 6 |
| [ascon-c](https://github.com/ascon/ascon-c) | cryptography | held out | CC0-1.0 | `446347f21b20` | 12 |
| [Basis Universal](https://github.com/BinomialLLC/basis_universal) | image and video | held out | Apache-2.0 | `c9891ef68870` | 8 |
| [BLAKE2 reference package](https://github.com/BLAKE2/BLAKE2) | cryptography | dev | CC0-1.0 | `ed1974ea8343` | 10 |
| [BLASFEO](https://github.com/giaf/blasfeo) | dense numerics | held out | BSD-2-Clause | `1fe2654d7a1c` | 11 |
| [Blend2D](https://github.com/blend2d/blend2d) | image and video | held out | Zlib | `58ca9460b413` | 15 |
| [cbitset](https://github.com/lemire/cbitset) | sorting, searching, bits and data structures | dev | Apache-2.0 | `5abfc038260c` | 15 |
| [cglm](https://github.com/recp/cglm) | physics and geometry | held out | MIT | `b9b570b78d58` | 15 |
| [CharLS](https://github.com/team-charls/charls) | image and video | dev | BSD-3-Clause | `9c0a42b0d894` | 15 |
| [ChibiHash](https://github.com/N-R-K/ChibiHash) | hashing | held out | Unlicense | `7159bfafc656` | 6 |
| [Chipmunk2D](https://github.com/slembcke/Chipmunk2D) | physics and geometry | dev | MIT | `f2f3d66220b8` | 15 |
| [CLAPACK](https://github.com/alphacep/clapack) | dense numerics | dev | BSD-3-Clause | `eb94c6c9e918` | 15 |
| [CMSIS-DSP](https://github.com/ARM-software/CMSIS-DSP) | audio and DSP | dev | Apache-2.0 | `6c27d38bd524` | 15 |
| [CMSIS-NN](https://github.com/ARM-software/CMSIS-NN) | machine-learning inference kernels | dev | Apache-2.0 | `8101bfde2fe5` | 15 |
| [cppcodec](https://github.com/tplgy/cppcodec) | parsing, formatting and transcoding | dev | MIT | `8019b8b580f8` | 6 |
| [DaisySP](https://github.com/electro-smith/DaisySP) | audio and DSP | dev | MIT | `2c72eaf9eac5` | 15 |
| [despacer](https://github.com/lemire/despacer) | parsing, formatting and transcoding | dev | BSD-3-Clause | `3b98ce22f734` | 15 |
| [DirectXMath](https://github.com/microsoft/DirectXMath) | physics and geometry | dev | MIT | `d9639569f69b` | 15 |
| [DPDK](https://github.com/DPDK/dpdk) | checksums and error correction | held out | BSD-3-Clause | `ddb3b0c47d17` | 8 |
| [Easel](https://github.com/EddyRivasLab/easel) | bioinformatics | held out | BSD-2-Clause | `07ca83ba9ef0` | 15 |
| [EASTL](https://github.com/electronicarts/EASTL) | sorting, searching, bits and data structures | held out | BSD-3-Clause | `e323f67e5d93` | 15 |
| [ed25519-donna](https://github.com/floodyberry/ed25519-donna) | cryptography | dev | LicenseRef-Public-Domain | `8757bd4cd209` | 15 |
| [EVE](https://github.com/jfalcou/eve) | dense numerics | dev | BSL-1.0 | `00e33fd102ad` | 15 |
| [Faiss](https://github.com/facebookresearch/faiss) | machine-learning inference kernels | held out | MIT | `afa299349ef3` | 15 |
| [fastapprox](https://github.com/romeric/fastapprox) | dense numerics | dev | BSD-3-Clause | `ccc534400ec3` | 15 |
| [fast-crc32](https://github.com/corsix/fast-crc32) | checksums and error correction | held out | MIT | `13f5289ceb60` | 15 |
| [FastDifferentialCoding](https://github.com/lemire/FastDifferentialCoding) | compression and integer codecs | dev | Apache-2.0 | `714a9febba97` | 8 |
| [fast-hash](https://github.com/ztanml/fast-hash) | hashing | held out | MIT | `ae4eca649086` | 2 |
| [fast-hex](https://github.com/zbjornson/fast-hex) | parsing, formatting and transcoding | held out | MIT | `1710bca9f203` | 12 |
| [fastp](https://github.com/OpenGene/fastp) | bioinformatics | held out | MIT | `ee125a52fdda` | 10 |
| [fastText](https://github.com/facebookresearch/fastText) | machine-learning inference kernels | held out | MIT | `1142dc4c4ecb` | 15 |
| [FBGEMM](https://github.com/pytorch/FBGEMM) | machine-learning inference kernels | dev | BSD-3-Clause | `822fde36bf1a` | 15 |
| [GmSSL](https://github.com/guanzhi/GmSSL) | cryptography | held out | Apache-2.0 | `9a9584017ad5` | 15 |
| [HandmadeMath](https://github.com/HandmadeMath/HandmadeMath) | physics and geometry | held out | CC0-1.0 | `661fef0893bc` | 15 |
| [Haraka v2](https://github.com/kste/haraka) | cryptography | dev | MIT | `74d7f4e0a2c7` | 12 |
| [Intel HEXL](https://github.com/intel/hexl) | big-number arithmetic | held out | Apache-2.0 | `66940b64e94d` | 14 |
| [HIIR](https://github.com/unevens/hiir) | audio and DSP | held out | WTFPL | `4589fedb4d08` | 15 |
| [hnswlib](https://github.com/nmslib/hnswlib) | machine-learning inference kernels | dev | Apache-2.0 | `ca426729609b` | 14 |
| [htscodecs](https://github.com/samtools/htscodecs) | bioinformatics | dev | BSD-3-Clause | `faddc1132f64` | 10 |
| [ICU4C](https://github.com/unicode-org/icu) | parsing, formatting and transcoding | dev | Unicode-3.0 | `3c0552eff408` | 15 |
| [Kalign](https://github.com/TimoLassmann/kalign) | bioinformatics | held out | Apache-2.0 | `af567a07d106` | 14 |
| [KANN](https://github.com/attractivechaos/kann) | machine-learning inference kernels | held out | MIT | `e260712e414e` | 15 |
| [CRC](https://github.com/komrad36/CRC) | checksums and error correction | held out | MIT | `dc5401fdd9d8` | 14 |
| [Kvazaar](https://github.com/ultravideo/kvazaar) | image and video | held out | BSD-3-Clause | `e5f407fb9463` | 15 |
| [Leptonica](https://github.com/DanBloomberg/leptonica) | image and video | dev | BSD-2-Clause | `fefdc0b5cc7c` | 15 |
| [Lexbor](https://github.com/lexbor/lexbor) | parsing, formatting and transcoding | held out | Apache-2.0 | `1e0ce8253c01` | 13 |
| [libaec](https://github.com/MathisRosenhauer/libaec) | compression and integer codecs | held out | BSD-2-Clause | `41eeb90c6a03` | 15 |
| [libebur128](https://github.com/jiixyj/libebur128) | audio and DSP | held out | MIT | `1f3fc73c9526` | 8 |
| [libflagstats](https://github.com/mklarqvist/libflagstats) | bioinformatics | dev | Apache-2.0 | `93f68238b662` | 8 |
| [libhat](https://github.com/BasedInc/libhat) | string, memory and text search | held out | MIT | `d4584e0f31da` | 10 |
| [liblc3](https://github.com/google/liblc3) | audio and DSP | held out | Apache-2.0 | `f9c127fd3597` | 15 |
| [LIBLINEAR](https://github.com/cjlin1/liblinear) | machine-learning inference kernels | held out | BSD-3-Clause | `491c9f1188b9` | 14 |
| [libmpdec](https://github.com/python/cpython) | big-number arithmetic | held out | BSD-2-Clause | `60403a5409ff` | 15 |
| [libsais](https://github.com/IlyaGrebnov/libsais) | compression and integer codecs | held out | Apache-2.0 | `9dfb327003f4` | 15 |
| [libslz](https://github.com/wtarreau/libslz) | compression and integer codecs | held out | MIT | `f7b592759e62` | 10 |
| [LibTIFF](https://gitlab.com/libtiff/libtiff) | image and video | dev | libtiff | `55e34bda4d3a` | 15 |
| [linear-vs-binary-search](https://github.com/stgatilov/linear-vs-binary-search) | sorting, searching, bits and data structures | held out | MIT | `88abcbac5779` | 10 |
| [llama2.c](https://github.com/karpathy/llama2.c) | machine-learning inference kernels | dev | MIT | `350e04fe3543` | 10 |
| [LMDB](https://github.com/LMDB/lmdb) | columnar and database engines | dev | OLDAP-2.8 | `ba47717cc877` | 7 |
| [lwIP](https://github.com/lwip-tcpip/lwip) | checksums and error correction | held out | BSD-3-Clause | `af676ca4fc19` | 6 |
| [miniaudio](https://github.com/mackron/miniaudio) | audio and DSP | held out | Unlicense OR MIT-0 | `877ea4a7c260` | 15 |
| [Microsoft STL](https://github.com/microsoft/STL) | sorting, searching, bits and data structures | dev | Apache-2.0 WITH LLVM-exception | `7581ffdf333e` | 15 |
| [mx3](https://github.com/jonmaiga/mx3) | hashing | dev | CC0-1.0 | `48924ee743d7` | 8 |
| [nanoarrow](https://github.com/apache/arrow-nanoarrow) | columnar and database engines | held out | Apache-2.0 | `b97a077a5a90` | 15 |
| [nanoflann](https://github.com/jlblancoc/nanoflann) | physics and geometry | dev | BSD-2-Clause | `1653a234d762` | 15 |
| [Nano SVG](https://github.com/memononen/nanosvg) | image and video | held out | Zlib | `239e102ec2c6` | 8 |
| [nginx](https://github.com/nginx/nginx) | parsing, formatting and transcoding | held out | BSD-2-Clause | `85d351d17423` | 15 |
| [hash-garage](https://github.com/gzm55/hash-garage) | hashing | held out | BSD-2-Clause | `c7a5419dfc87` | 4 |
| [oblas](https://github.com/sleepybishop/oblas) | checksums and error correction | dev | MIT | `73830b455855` | 15 |
| [Open Dynamics Engine](https://github.com/thomasmarsh/ODE) | physics and geometry | held out | BSD-3-Clause | `bcfb66cd5e18` | 13 |
| [OpenColorIO](https://github.com/AcademySoftwareFoundation/OpenColorIO) | image and video | held out | BSD-3-Clause | `056325d88424` | 15 |
| [OpenEXR](https://github.com/AcademySoftwareFoundation/openexr) | image and video | dev | BSD-3-Clause | `b1dcf0edb629` | 15 |
| [OpenH264](https://github.com/cisco/openh264) | image and video | dev | BSD-2-Clause | `d6f1960cdd74` | 14 |
| [OpenJPH](https://github.com/aous72/OpenJPH) | image and video | held out | BSD-2-Clause | `27f647d8ef49` | 15 |
| [OpenZL](https://github.com/facebook/openzl) | compression and integer codecs | dev | BSD-3-Clause | `21b6b66e4a20` | 15 |
| [OSQP](https://github.com/osqp/osqp) | dense numerics | held out | Apache-2.0 | `1572ae068e9c` | 15 |
| [ParPar](https://github.com/animetosho/ParPar) | checksums and error correction | dev | CC0-1.0 AND Zlib AND BSD-3-Clause | `f4fe1cee823b` | 15 |
| [pgvector](https://github.com/pgvector/pgvector) | columnar and database engines | held out | PostgreSQL | `b41c7f8fb949` | 15 |
| [PlutoVG](https://github.com/sammycage/plutovg) | image and video | dev | MIT | `557a81886f08` | 15 |
| [PostgreSQL](https://github.com/postgres/postgres) | columnar and database engines | dev | PostgreSQL | `b737f47d98d5` | 15 |
| [PRVHASH](https://github.com/avaneev/prvhash) | random-number generation | dev | MIT | `6602157d19d0` | 15 |
| [QuestDB](https://github.com/questdb/questdb) | columnar and database engines | dev | Apache-2.0 | `af0a8b07fc95` | 15 |
| [RapidFuzz](https://github.com/rapidfuzz/rapidfuzz-cpp) | string, memory and text search | dev | MIT | `eaa38d63be43` | 15 |
| [raylib](https://github.com/raysan5/raylib) | physics and geometry | dev | Zlib | `bb2c3a0dae54` | 15 |
| [rollinghashcpp](https://github.com/lemire/rollinghashcpp) | hashing | dev | Apache-2.0 AND BSD-3-Clause | `5cb883b8692f` | 12 |
| [arrow-rs](https://github.com/apache/arrow-rs) | columnar and database engines | dev | Apache-2.0 | `5d46410e46b2` | 9 |
| [rust-bio](https://github.com/rust-bio/rust-bio) | bioinformatics | dev | MIT | `2d7094091f5c` | 13 |
| [biquad](https://github.com/korken89/biquad-rs) | audio and DSP | dev | MIT OR Apache-2.0 | `8bcd1b04fda9` | 8 |
| [bstr](https://github.com/BurntSushi/bstr) | string, memory and text search | dev | MIT OR Apache-2.0 | `cb7e1d40741c` | 9 |
| [crc](https://github.com/mrhooray/crc-rs) | checksums and error correction | held out | MIT OR Apache-2.0 | `2c8fd9615d62` | 15 |
| [dasp](https://github.com/RustAudio/dasp) | audio and DSP | held out | MIT OR Apache-2.0 | `221b81038c52` | 15 |
| [data-encoding](https://github.com/ia0/data-encoding) | parsing, formatting and transcoding | held out | MIT | `834737d9c3dc` | 14 |
| [encoding_rs](https://github.com/hsivonen/encoding_rs) | parsing, formatting and transcoding | held out | (Apache-2.0 OR MIT) AND BSD-3-Clause | `8e8556af3cf9` | 3 |
| [fastrand](https://github.com/smol-rs/fastrand) | random-number generation | dev | Apache-2.0 OR MIT | `7a1cc2c69ebd` | 6 |
| [fixedbitset](https://github.com/petgraph/fixedbitset) | sorting, searching, bits and data structures | held out | MIT OR Apache-2.0 | `c2aa9b71f625` | 15 |
| [foldhash](https://github.com/orlp/foldhash) | hashing | dev | Zlib | `8f878c636fda` | 8 |
| [glam](https://github.com/bitshifter/glam-rs) | physics and geometry | held out | MIT OR Apache-2.0 | `d902673a966c` | 15 |
| [RustCrypto hashes](https://github.com/RustCrypto/hashes) | cryptography | dev | MIT OR Apache-2.0 | `9efc7ca3478f` | 10 |
| [memchr](https://github.com/BurntSushi/memchr) | string, memory and text search | held out | Unlicense OR MIT | `9a179612d1a5` | 15 |
| [nalgebra](https://github.com/dimforge/nalgebra) | dense numerics | held out | Apache-2.0 | `5f927f6c821d` | 15 |
| [ndarray](https://github.com/rust-ndarray/ndarray) | dense numerics | held out | MIT OR Apache-2.0 | `2cf23d6abf5f` | 15 |
| [num-bigint](https://github.com/rust-num/num-bigint) | big-number arithmetic | held out | MIT OR Apache-2.0 | `33c59ba44b7b` | 12 |
| [palette](https://github.com/Ogeon/palette) | image and video | held out | MIT OR Apache-2.0 | `0a516fed5e94` | 15 |
| [parry3d](https://github.com/dimforge/parry) | physics and geometry | held out | Apache-2.0 | `3383f51cbbe9` | 15 |
| [png](https://github.com/image-rs/image-png) | image and video | dev | MIT OR Apache-2.0 | `2a3f980245e3` | 15 |
| [reed-solomon-simd](https://github.com/AndersTrier/reed-solomon-simd) | checksums and error correction | dev | MIT AND BSD-3-Clause | `df1b4fee7f28` | 3 |
| [rust-random rngs](https://github.com/rust-random/rngs) | random-number generation | held out | MIT OR Apache-2.0 | `aeaa3f312f91` | 15 |
| [rten-vecmath and rten-simd](https://github.com/robertknight/rten) | machine-learning inference kernels | held out | MIT OR Apache-2.0 | `96147920a58f` | 15 |
| [ruint](https://github.com/alloy-rs/ruint) | big-number arithmetic | dev | MIT | `be3f8050d63d` | 15 |
| [streamvbyte64](https://github.com/mccullocht/streamvbyte64) | compression and integer codecs | dev | MIT OR Apache-2.0 | `595d13f0fb8e` | 15 |
| [triple_accel](https://github.com/Daniel-Liu-c0deb0t/triple_accel) | bioinformatics | held out | MIT | `e921c1450a78` | 8 |
| [twox-hash](https://github.com/shepmaster/twox-hash) | hashing | held out | MIT | `0222275b9e2f` | 6 |
| [zune-imageprocs](https://github.com/etemesi254/zune-image) | image and video | dev | MIT OR Apache-2.0 OR Zlib | `33d808a81db8` | 15 |
| [Realtime Math](https://github.com/nfrechette/rtm) | physics and geometry | dev | MIT | `f3554f25419f` | 15 |
| [s2n-bignum](https://github.com/awslabs/s2n-bignum) | big-number arithmetic | dev | Apache-2.0 OR ISC OR MIT-0 | `2f812f528d70` | 7 |
| [Safe C Library](https://github.com/intel/safestringlib) | string, memory and text search | held out | MIT | `f4491915cc68` | 13 |
| [SDL](https://github.com/libsdl-org/SDL) | image and video | held out | Zlib | `5bd067cf1f16` | 15 |
| [sdsl-lite 3](https://github.com/xxsds/sdsl-lite) | sorting, searching, bits and data structures | dev | BSD-3-Clause | `7696536affb1` | 15 |
| [Microsoft SEAL](https://github.com/microsoft/SEAL) | big-number arithmetic | dev | MIT | `61cc4c779e4f` | 15 |
| [SHISHUA](https://github.com/espadrine/shishua) | random-number generation | held out | CC0-1.0 | `28ab108f9532` | 14 |
| [Simon and Speck for SUPERCOP](https://github.com/nsacyber/simon-speck-supercop) | cryptography | held out | CC0-1.0 | `5bba85c30940` | 10 |
| [NumKong](https://github.com/ashvardanian/SimSIMD) | machine-learning inference kernels | held out | Apache-2.0 | `de20ea8b6347` | 15 |
| [Skein3Fish](https://github.com/wernerd/Skein3Fish) | cryptography | held out | LicenseRef-Public-Domain AND MIT AND Brian-Gladman-3-Clause | `00e925444c2c` | 15 |
| [Skia](https://github.com/google/skia) | image and video | dev | BSD-3-Clause | `a7d4b8d5534f` | 15 |
| [sphlib](https://github.com/aidansteele/sphlib) | cryptography | dev | MIT | `e9833f0de130` | 15 |
| [SQLite](https://github.com/sqlite/sqlite) | columnar and database engines | held out | blessing | `aa57340633b5` | 9 |
| [sse-popcount](https://github.com/WojciechMula/sse-popcount) | sorting, searching, bits and data structures | dev | BSD-2-Clause | `138c91e21c3e` | 15 |
| [sort](https://github.com/swenson/sort) | sorting, searching, bits and data structures | held out | MIT | `b2066b517441` | 12 |
| [SymCrypt](https://github.com/microsoft/SymCrypt) | cryptography | held out | MIT | `4862cabd16a9` | 15 |
| [ThorVG](https://github.com/thorvg/thorvg) | image and video | dev | MIT | `e1b69cc30eec` | 15 |
| [TinyMT](https://github.com/MersenneTwister-Lab/TinyMT) | random-number generation | dev | BSD-3-Clause | `fabd14128db2` | 14 |
| [tlx](https://github.com/tlx/tlx) | string, memory and text search | dev | BSL-1.0 | `154b427a6f9f` | 15 |
| [Tina's Random Number Generator Library](https://github.com/rabauke/trng4) | random-number generation | held out | BSD-3-Clause | `66ccbba1a0be` | 15 |
| [usrsctp](https://github.com/sctplab/usrsctp) | checksums and error correction | dev | BSD-3-Clause | `c8aebc95f877` | 4 |
| [utf8](https://github.com/cyb70289/utf8) | parsing, formatting and transcoding | dev | MIT | `f454933058e1` | 14 |
| [Valkey](https://github.com/valkey-io/valkey) | columnar and database engines | held out | BSD-3-Clause | `2f51335a6a69` | 15 |
| [VSEARCH](https://github.com/torognes/vsearch) | bioinformatics | dev | BSD-2-Clause | `c5b5f1e94b9c` | 10 |
| [waterhash](https://github.com/tommyettinger/waterhash) | hashing | dev | Unlicense | `49f5cf0b63b9` | 6 |
| [WavPack](https://github.com/dbry/WavPack) | audio and DSP | dev | BSD-3-Clause | `adc4ad3eeb20` | 7 |
| [WebRTC](https://webrtc.googlesource.com/src) | audio and DSP | dev | BSD-3-Clause | `359b67986e48` | 15 |
| [WFA2-lib](https://github.com/smarco/WFA2-lib) | bioinformatics | held out | MIT | `f2f535b183ef` | 14 |
| [Wuffs](https://github.com/google/wuffs-mirror-release-c) | image and video | held out | Apache-2.0 OR MIT | `04a296e3ba98` | 15 |
| [zimg](https://github.com/sekrit-twc/zimg) | image and video | held out | WTFPL | `61d7ab240bcb` | 15 |
