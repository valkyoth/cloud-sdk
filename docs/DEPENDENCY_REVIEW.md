# Dependency Review Digest
This document consolidates release dependency reviews. Earlier complete snapshots remain available from their signed Git tags and repository history.
Add future release sections here instead of creating another version-named file. Current policies live in the focused documents linked from each release note and in the release roadmap.

## v1.2.0

The [Scaleway dependency review](SCALEWAY_DEPENDENCIES.md) records all four
lockfile deltas against v1.1.4. Provider protocols and native transports are
opt-in. The fuzz harness, Unix credential-file tests and schema conversion tools
are not runtime dependencies.

## v1.1.4

The four graphs refresh TLS, HTTP, runtime, serialization and build dependencies. SPDX 0.13.8 restores MSRV compatibility. No new direct runtime dependency.

| Lockfile | Package | Previous record SHA-256 | Current record SHA-256 |
| --- | --- | --- | --- |
| `Cargo.lock` | `android_system_properties` | `-` | `7f46741b7763edffd5bffe73777504e988fee41ad812f6a2045ce3e1ecd9d78a` |
| `Cargo.lock` | `aws-lc-rs` | `98afc6f2adc77afe214193908c46eb80092ccd7b876750f8362d3444498a043a` | `0b7247b8065d5bc0c1cf365134281b1f895bba39ad7ef847f9455575e36d0219` |
| `Cargo.lock` | `aws-lc-sys` | `a28225d127bc54c03e66c384a431c50ccb9dac7f370560a165c958181c089971` | `3360aee524fc828579cc6ac01e4152bf71a5c4c79714baf92a6062e5b5b5acaa` |
| `Cargo.lock` | `base64-ng` | `2d732e918c11d366869aa315daecc267c7a8109d3e633169a2bb9062ef3d39e3` | `b71a1185ea21b7f86f31a6d7c53a20daa8b6724f60d2aedef23567e2a95cfa1a` |
| `Cargo.lock` | `block-buffer` | `098f19690ebcdfafedd1f7008cbf3d22af408f77f74965091b12ecc9062d52cf` | `503b735e8d86aefecea0b189dfe37abe3fdaaf2ca85a54a7eed70cd4fa1243a6` |
| `Cargo.lock` | `cc` | `0ef64ebf19b78d8296a572813360d74919dd342990ca82decc76cb23e877fc33` | `203d42c00da50722b9bc37fdf7b1d2877039ea917a28d74d432e4f2576c7f5e2` |
| `Cargo.lock` | `cloud-sdk` | `a07ff8ac88fee3393d175ff11f22f6d5bb90921331ca9f9d00c493db99504f45` | `b38bf9fd1de1776f04a64fbf7a2d5e20373009ae88171a3545006a367e47ff44` |
| `Cargo.lock` | `cloud-sdk-cratesio` | `4ab8118b2740bb4be9a0c7274d56f337ac75d591faf8598780a95a011c3d220d` | `c41404e8e1e8396a88196c46a073efbe21629c6693e8c2b2565de66401cd09ad` |
| `Cargo.lock` | `cloud-sdk-hetzner` | `c24a81cb32fd9e5d59e88eaaeaf411c0c83f41f25a5321b8672e8c3254686b11` | `ec5aa71fbc7f7147db4c4097aa7ad63de5e3ab301f3a54f38540d984409807ff` |
| `Cargo.lock` | `cloud-sdk-reqwest` | `bd5059823d11aaad3fc6d79407f626b241aa74b7a973965a205e33ae37a3893b` | `d10aa563e9ebd2511d0056b0a21d67ed6208c277a2bfc814c08097156b117a8c` |
| `Cargo.lock` | `cloud-sdk-sanitization` | `eb586f74a4c98bd99697167b78c1b7f1f58e251c8cffe7dc7c374277059270f7` | `a39e4a1c31bda2b6acf94f1baf4d8ba0dfd23c4002f21868493110ba20805e03` |
| `Cargo.lock` | `cloud-sdk-testkit` | `00fe3e971dc1388d7a4bf00d03f7b5fb3540204b1cdcb02adedf8bd245bbce31` | `4bbcb31a2bf6d0ac407cd25db1fe3454bbbd8d3d0d03f352fbababb00b635448` |
| `Cargo.lock` | `combine` | `9987e44631a4bbd6db6cdbdbb1f7894cb4d0ecb9a3e3bd029f97e4f17239eb4c` | `-` |
| `Cargo.lock` | `cpufeatures` | `38b0da151de64a891265bdb9313afc403f21a96fea0c6853b320f569c48d1d6c` | `ed580c03313da5b62caaa7c6f55a4968035898062518b839dc1d5b549ac48984` |
| `Cargo.lock` | `find-msvc-tools` | `2b8108e56a12dc77d6de44d376ad752c9a4fd8ef8f7c456c82cacd2a80162b44` | `0b06d022ce662c19035dbd9995e82852419e3e8efbf166519f7af0996c09ee28` |
| `Cargo.lock` | `fs_extra` | `e3e3eed4c27e4b213652fdfff26fd767ea56de7073a8f5980df7ff8189c8fc6a` | `-` |
| `Cargo.lock` | `getrandom` | `843866315605f1c040f87e605e7ba4784e0beea916a6beeab2947e0610477650` | `5ab312548369bb2c59df7ffc8fc2447e1da85423b3df5085d2a0f07d8e393a04` |
| `Cargo.lock` | `http` | `fd0c286140e67d9bc73221054f1c85ac5bc1171e9e911912a340c6cc4ff2535c` | `08b5b3f088b5a705eb6eb5c78cec76dd3f3a4ef97acc8ac35a7800d2d7a51f5f` |
| `Cargo.lock` | `hybrid-array` | `9b039153885ac1d03489dc0d346d2f28aa358e09b3d7f3285fabaabc2684d0f4` | `c457bfabff6adf0b9430e1bac098088bbcfe6afb92adcac8b4b503b9586610cf` |
| `Cargo.lock` | `hyper` | `e589dc43fe9aeb6296faa3b7f4472e3e1f057e4829c018ef592e126c2c4f1a0b` | `22f408ae6bad7efb1ce474c1c642470a5faad3db947a85441bf73d86c5b727cd` |
| `Cargo.lock` | `hyper-rustls` | `bc2e27c0b6196076ed4ef42f4fc6f709d497e7410391cb939a97fbb81174480c` | `d27085a216b3f9addb87e43adb51482e4ca33b9e23da82c98db1b26cc1c94199` |
| `Cargo.lock` | `hyper-util` | `f5270bf213417c65ea8539e2d223b0d22e33df2862a6743696bae0667e9dba71` | `e32eda214ca79cebcef2ba4ba306cc3e4b667979e04a7a9e223a918b7b04cb9e` |
| `Cargo.lock` | `jni` | `6278768fe72271641e54b0fe1203a8e11c689a1aed7815ee5ddf1a5b88ffb563` | `c0d240c4486635a43249be3925e136194c68656c17e66aaedeb5b5f43e7136ed` |
| `Cargo.lock` | `jni-macros` | `4776df8be2195577ae50279466b303765e78b9c7207510ece06f323916f9d215` | `68c4f9c55aea41853b25cb6d87c18911bdc2e896ed60c7f89ecc78a93e82cebd` |
| `Cargo.lock` | `jobserver` | `84220a40104a9a349f8dc38b48f8ece5e6f88a8d3de5996facff43f93f70cbfc` | `de0c7cda0843fe2641bd8ea9593f8d03c26635e6ebc04674bfcc50d4c9413428` |
| `Cargo.lock` | `js-sys` | `13755355a0526660bd132f8df3d277cb1cb9db5d4c1b1677d9c401ea2dbca846` | `814afce07b24b71d4d32e88ec943f1b405888b7e56d1b95577ebe822b73058f8` |
| `Cargo.lock` | `libc` | `bcadc804972ac7d62830e7c820799ddcd64526da665ecf587e3a4dfcec14b694` | `c60b587c1148c80101197dff468c90632d4ea62b27a29b3191eb010c243ca69c` |
| `Cargo.lock` | `memchr` | `6624c8600c3a23ade71d7875463d997dcde6da1724d789a19d2ff80e39817e68` | `cd4f5b0bfc5867ba0bb63cc205f670893b0697e1bb3553b25fea17c06edec007` |
| `Cargo.lock` | `mio` | `765df8acc3b55718b40983f8e5d8ad674c2cf3759d8a5597456818d9dace1d58` | `c65dd7233ff3cc2d37fa7e8c732ecc88c1a5736ddec323bbe9e2debf06f8cdd1` |
| `Cargo.lock` | `ovhcloud-v2-probe` | `0cfbad978c8931b707ec5981ba49e17ec29adaebb77ec31ed801b6891a50da53` | `3f8f5cb0c1b2e86520f0638935ca1721153fdf9fb83959e9ef269cf1e5800732` |
| `Cargo.lock` | `pin-project-lite` | `d1f10a73468eaf88f60b6fa4f7152720b21c4ab35a350ebd3f48155d728f9e24` | `b6c80f44c50f7036bace39fde03d8e55460dd7bbcabe59d3427810c0349af94a` |
| `Cargo.lock` | `quinn-proto` | `643856cb0ac5abd515fb0454f80570db9a97c985e2c1643511e646230e09c960` | `357c439ea7bc2e1c41d3929a2ede2b870d82f62a7e82e3d86d3ccb8074517639` |
| `Cargo.lock` | `r-efi` | `2cd4367bb09f15703f65b29e5b3d3d65d0459a751a182c05301c8c3aad8b205e` | `852cbd2aef1c02781fea257c53ce34afa76fda695cbdbb1654182c3fa6234859` |
| `Cargo.lock` | `rand` | `c9078cd95c2efa6ee858ff62a2e15028b13d0f2ab160e445b8c8d1c01055d7bb` | `b2829b5886fe8139462167e4c85b870887a71d328f9c73ba75df7b775bef1775` |
| `Cargo.lock` | `rustc-hash` | `49a07189241b48374545c76dcbcbeac72c2edf8b0ec5d2c0288bf1ad13fa3ff2` | `6f9e42de49b599378cf872f95043e1d80fff873b2c35ee4c0b4f94e9a1622580` |
| `Cargo.lock` | `rustix` | `dbe42b423f5cb044c92db6873bde5752db8ac38e596ae757e8620115ab2e943e` | `0d4641ac23378089d467a47e6d5c37bc4ba23072366cd10f6ed279aca58d28b7` |
| `Cargo.lock` | `rustls` | `a95c93f70afc519b67cab70ca1307ba8ce8947b7e8b4db8a63ebd65c8ebb50ca` | `45959734de94542636c4cd1c62a257f48a256c9ddfb35c86498146cd31eb28c0` |
| `Cargo.lock` | `same-file` | `afd672b7bc199112cea28416b5801b7b1a45fdeff9c88fa6f9c1c8907763e439` | `-` |
| `Cargo.lock` | `sanitization` | `df22d450b6b014e9a7a2fd78eafa0f13f04530c4f16bf608e2d114f693138b42` | `a696296a472c48038f2e8d6f66b4e04053395591a7be6092c8569f652d120e8a` |
| `Cargo.lock` | `schannel` | `57e4f61dad1e8e07a37e83980476363b8de2ce66a092bbf4b4004ea6fd9f9e7e` | `06251ca7a361a9895e3783fa457b5fb95daf2d91d68e60181fbc38460a21054b` |
| `Cargo.lock` | `serde` | `cf6619c8413e544f4ab6856a3d3edeeb01235d7d9f5f14e63a9ef4430896c639` | `07c41da2df7495eef0be132141b43cd15a5cd5213cde5d231912da8286250244` |
| `Cargo.lock` | `serde_core` | `f0675e7acbab0b4949255b27bb0372e9b2589bee85f9202daf673f2c7879390f` | `bab36069f1aa12d6a4cdb5f6c21965d1414b3d5d97019c38508bd24c1a89f546` |
| `Cargo.lock` | `serde_derive` | `1cc72675232dcd1a517dbd21f9ccd31dc743f001dd177d1310ca88bbf882a8b6` | `5b6a1e63ce41c1154c7b2374304852217ffafc652d5aba9c2376afc48704f68f` |
| `Cargo.lock` | `serde_json` | `2ea66f87f8e73fb34c40f22ebfe15f2e82d2c65cfc48f4a8afde17e52d1d28e7` | `02426cff6f2dab2ebdcbc6c3c9ae95040941176151cf06133162d509dd96f8c9` |
| `Cargo.lock` | `simd_cesu8` | `6c09499bb808da3a68a9fe16a2188ddc472e2a54853507eef02104332d63e2b4` | `c58e2c1674550a112687d49190b87bfcdd6e06b8784f8767a41196bc736c4685` |
| `Cargo.lock` | `smallvec` | `39ac4b684c038f0449064be03e759429b862c074d0296877579c922606203ca0` | `af3c9aede6a85415509b4677fb3fa192d8ce24c04c33aa65b72c8e03193d9be1` |
| `Cargo.lock` | `socket2` | `bbd300ddb7cf7a56afa6b63937d6adbfcd3232b6dd7f02c4bea7f38202dffe5e` | `225ac1eba8565fd965bfa27be18665d2fdd359961e5114036ac2db829be27db3` |
| `Cargo.lock` | `spdx` | `63ad65ca3e731519e96b8272e1e39ffc76f105ff3f5b2df87bbc4bcb620e9feb` | `e28e2d60a60d245df2101db2c9f81f761bc60e811fd25fb52b644489b7921de7` |
| `Cargo.lock` | `sync_wrapper` | `0fda72726a2c6d3312ecbdac705722d2dcb01644c5c857850b20b025e14d465d` | `0ade92cc827a108ae8755cc673259b16dbce834dfb0aa0cdf4900bd00e9e35a2` |
| `Cargo.lock` | `thiserror` | `09872282f8886e5aa0ca6bdac3063a15b3fd9c192fe69a6e86a68aba9cdf7387` | `bb3759ab79c5fe45dff6fef53f9990124a08f9bb4823901088ced0b5d5bb5540` |
| `Cargo.lock` | `thiserror-impl` | `362237c3841e382572b9014e0ca03bf7dfa260cb5002f3f8ea9396c813afb80a` | `eff80fdff409d7d8ef5250cab710cbc60ffa2650133b31ffe9284f81d146b5a7` |
| `Cargo.lock` | `tokio` | `94b59d7e80fedc309217994de51d1dd132e3d05431ad5393fff9f9cc0b44343a` | `012929427cb24f6da2c2ecb9aeb13ae2ddbf38950bec4fcf638fb268ef2a3f5d` |
| `Cargo.lock` | `tracing` | `a22b1894448041c771337fb039a73bc95989d7032f821919e3569660fc4bb6fa` | `3d8c67b3e69aa4d86a9d2542a8d2155c4448f4b33ede5c89fa7fdb0e758e1508` |
| `Cargo.lock` | `tracing-core` | `815db9a2b13583cad4955830fac66c8a1127b9e52a32125f01122a662e60e55c` | `52509b77f1d9b1663514d369d459046cc7e75dad4eadcf99e9ef19c9c2723010` |
| `Cargo.lock` | `walkdir` | `ae6e21847fe9acdd81a5946fc2f0fafd4a4fb160a538030f91ce9ec02ff4cef9` | `-` |
| `Cargo.lock` | `wasm-bindgen` | `72d541e20fbc953cf9df87810aa2b34237938a48acba5bdd025156570d6c1f84` | `7fbe9ca472b5ebc074dc0514cc0b58f6a4f76b0c10211bc364a00a28d2f9b272` |
| `Cargo.lock` | `wasm-bindgen-futures` | `c53628217a955eb7defe1b9370daf8c42ad60821ba649c71d56b7b98bcca079a` | `b9a3b947254e3beaa09f55931da46fb880c729be28b59e15f001133d57a394f9` |
| `Cargo.lock` | `wasm-bindgen-macro` | `e6f54b22f2d71692f2509bf928fbba0129889c706b3217bbc078e4018cb3eb89` | `3ee079571be4de2404f705cdbfbbc843f1050dee9cfa4c73f9ef9b6242006454` |
| `Cargo.lock` | `wasm-bindgen-macro-support` | `6c9d00809063d13bdf337fccd6f025bf96804dc81fea2b3e2cd53ace240246e1` | `8f5aaf5944ec009e75d44372e41b78f085beddc975b0590feff9a12ac9500099` |
| `Cargo.lock` | `wasm-bindgen-shared` | `3bf62dc594140a70127575f06d978d8126b6db8aebfe5108ff8a6ad1322c99c2` | `e9c639bbff4bb39c73aed091fc1af01035bc3fe1906b5b32cac64e810e4745fe` |
| `Cargo.lock` | `web-sys` | `e4783d35a9e5b3573e53b07c44ca312c792ca524652f747b439cd7d79f7ad0c7` | `21e6a1cc9b7ad98c04db0ba8791cf943b64c14c6ee2b92e65bdca4fe71ab8c5b` |
| `Cargo.lock` | `winapi-util` | `826ce1ea12e812827bc9a3dbdb0ce0b5463599a643e4af0adaa532786abe2907` | `-` |
| `Cargo.lock` | `windows-link` | `d1693b9fe7cdf6875001e4cd83f2aa8a069a87e6ca137d87704fb3b23914c6d0` | `babb5bf9ee6c60e9d924feabb5396b1937e97a09b1452d5e232d43d99c4989ed` |
| `Cargo.lock` | `windows-sys` | `916410dfa049afc653715f77af3981f70748b0f900a4f70f4e7a050d8615ff02` | `06fb0f4d037485558f958a895121678fb3804c018baa6b0c688557b11db631a3` |
| `fuzz/Cargo.lock` | `android_system_properties` | `-` | `7f46741b7763edffd5bffe73777504e988fee41ad812f6a2045ce3e1ecd9d78a` |
| `fuzz/Cargo.lock` | `aws-lc-rs` | `98afc6f2adc77afe214193908c46eb80092ccd7b876750f8362d3444498a043a` | `0b7247b8065d5bc0c1cf365134281b1f895bba39ad7ef847f9455575e36d0219` |
| `fuzz/Cargo.lock` | `aws-lc-sys` | `a28225d127bc54c03e66c384a431c50ccb9dac7f370560a165c958181c089971` | `3360aee524fc828579cc6ac01e4152bf71a5c4c79714baf92a6062e5b5b5acaa` |
| `fuzz/Cargo.lock` | `base64-ng` | `2d732e918c11d366869aa315daecc267c7a8109d3e633169a2bb9062ef3d39e3` | `b71a1185ea21b7f86f31a6d7c53a20daa8b6724f60d2aedef23567e2a95cfa1a` |
| `fuzz/Cargo.lock` | `block-buffer` | `098f19690ebcdfafedd1f7008cbf3d22af408f77f74965091b12ecc9062d52cf` | `503b735e8d86aefecea0b189dfe37abe3fdaaf2ca85a54a7eed70cd4fa1243a6` |
| `fuzz/Cargo.lock` | `cc` | `0ef64ebf19b78d8296a572813360d74919dd342990ca82decc76cb23e877fc33` | `203d42c00da50722b9bc37fdf7b1d2877039ea917a28d74d432e4f2576c7f5e2` |
| `fuzz/Cargo.lock` | `cloud-sdk` | `791360fad7dc16b695b09b7ad55285553eb69ae0769eb689b399f6a704c55b33` | `c3ffc01965d32acb6f0b97d3b3dfdb283a9f9030ec3d7b8727e4c5d51c188380` |
| `fuzz/Cargo.lock` | `cloud-sdk-cratesio` | `534fdbd9214a91d9e05eb10981996e40016a94ec7be1ea8eef6caf006c038144` | `0f972d4146fe5fd514fbd9fc08158bba6b0af8057ffc48ba1ab2da7d41bc2523` |
| `fuzz/Cargo.lock` | `cloud-sdk-hetzner` | `c97112492d346d5f8bcedc5594f59639ef3a19adbd597e7a519579ec13ddccf7` | `3776de716037639fe4c95aa687f25fde2436bb53bdf03b3a6f2cac9c606bdaa3` |
| `fuzz/Cargo.lock` | `cloud-sdk-reqwest` | `bceaaa7fec9d75e7fb0efeeff2f878d9c68a03b82a724829794fbd9332308c05` | `ef111615cc9dc7a953b737e8116bd5dc13b685a017ef3112386c24a6253f4e01` |
| `fuzz/Cargo.lock` | `cloud-sdk-sanitization` | `eb586f74a4c98bd99697167b78c1b7f1f58e251c8cffe7dc7c374277059270f7` | `a39e4a1c31bda2b6acf94f1baf4d8ba0dfd23c4002f21868493110ba20805e03` |
| `fuzz/Cargo.lock` | `combine` | `9987e44631a4bbd6db6cdbdbb1f7894cb4d0ecb9a3e3bd029f97e4f17239eb4c` | `-` |
| `fuzz/Cargo.lock` | `cpufeatures` | `38b0da151de64a891265bdb9313afc403f21a96fea0c6853b320f569c48d1d6c` | `ed580c03313da5b62caaa7c6f55a4968035898062518b839dc1d5b549ac48984` |
| `fuzz/Cargo.lock` | `find-msvc-tools` | `2b8108e56a12dc77d6de44d376ad752c9a4fd8ef8f7c456c82cacd2a80162b44` | `0b06d022ce662c19035dbd9995e82852419e3e8efbf166519f7af0996c09ee28` |
| `fuzz/Cargo.lock` | `fs_extra` | `e3e3eed4c27e4b213652fdfff26fd767ea56de7073a8f5980df7ff8189c8fc6a` | `-` |
| `fuzz/Cargo.lock` | `getrandom` | `843866315605f1c040f87e605e7ba4784e0beea916a6beeab2947e0610477650` | `5ab312548369bb2c59df7ffc8fc2447e1da85423b3df5085d2a0f07d8e393a04` |
| `fuzz/Cargo.lock` | `http` | `fd0c286140e67d9bc73221054f1c85ac5bc1171e9e911912a340c6cc4ff2535c` | `08b5b3f088b5a705eb6eb5c78cec76dd3f3a4ef97acc8ac35a7800d2d7a51f5f` |
| `fuzz/Cargo.lock` | `hybrid-array` | `9b039153885ac1d03489dc0d346d2f28aa358e09b3d7f3285fabaabc2684d0f4` | `c457bfabff6adf0b9430e1bac098088bbcfe6afb92adcac8b4b503b9586610cf` |
| `fuzz/Cargo.lock` | `hyper` | `e589dc43fe9aeb6296faa3b7f4472e3e1f057e4829c018ef592e126c2c4f1a0b` | `22f408ae6bad7efb1ce474c1c642470a5faad3db947a85441bf73d86c5b727cd` |
| `fuzz/Cargo.lock` | `hyper-rustls` | `bc2e27c0b6196076ed4ef42f4fc6f709d497e7410391cb939a97fbb81174480c` | `d27085a216b3f9addb87e43adb51482e4ca33b9e23da82c98db1b26cc1c94199` |
| `fuzz/Cargo.lock` | `hyper-util` | `f5270bf213417c65ea8539e2d223b0d22e33df2862a6743696bae0667e9dba71` | `e32eda214ca79cebcef2ba4ba306cc3e4b667979e04a7a9e223a918b7b04cb9e` |
| `fuzz/Cargo.lock` | `jni` | `6278768fe72271641e54b0fe1203a8e11c689a1aed7815ee5ddf1a5b88ffb563` | `c0d240c4486635a43249be3925e136194c68656c17e66aaedeb5b5f43e7136ed` |
| `fuzz/Cargo.lock` | `jni-macros` | `4776df8be2195577ae50279466b303765e78b9c7207510ece06f323916f9d215` | `68c4f9c55aea41853b25cb6d87c18911bdc2e896ed60c7f89ecc78a93e82cebd` |
| `fuzz/Cargo.lock` | `jobserver` | `84220a40104a9a349f8dc38b48f8ece5e6f88a8d3de5996facff43f93f70cbfc` | `de0c7cda0843fe2641bd8ea9593f8d03c26635e6ebc04674bfcc50d4c9413428` |
| `fuzz/Cargo.lock` | `js-sys` | `13755355a0526660bd132f8df3d277cb1cb9db5d4c1b1677d9c401ea2dbca846` | `814afce07b24b71d4d32e88ec943f1b405888b7e56d1b95577ebe822b73058f8` |
| `fuzz/Cargo.lock` | `libc` | `bcadc804972ac7d62830e7c820799ddcd64526da665ecf587e3a4dfcec14b694` | `c60b587c1148c80101197dff468c90632d4ea62b27a29b3191eb010c243ca69c` |
| `fuzz/Cargo.lock` | `memchr` | `6624c8600c3a23ade71d7875463d997dcde6da1724d789a19d2ff80e39817e68` | `cd4f5b0bfc5867ba0bb63cc205f670893b0697e1bb3553b25fea17c06edec007` |
| `fuzz/Cargo.lock` | `mio` | `765df8acc3b55718b40983f8e5d8ad674c2cf3759d8a5597456818d9dace1d58` | `c65dd7233ff3cc2d37fa7e8c732ecc88c1a5736ddec323bbe9e2debf06f8cdd1` |
| `fuzz/Cargo.lock` | `pin-project-lite` | `d1f10a73468eaf88f60b6fa4f7152720b21c4ab35a350ebd3f48155d728f9e24` | `b6c80f44c50f7036bace39fde03d8e55460dd7bbcabe59d3427810c0349af94a` |
| `fuzz/Cargo.lock` | `quinn-proto` | `643856cb0ac5abd515fb0454f80570db9a97c985e2c1643511e646230e09c960` | `357c439ea7bc2e1c41d3929a2ede2b870d82f62a7e82e3d86d3ccb8074517639` |
| `fuzz/Cargo.lock` | `r-efi` | `2cd4367bb09f15703f65b29e5b3d3d65d0459a751a182c05301c8c3aad8b205e` | `852cbd2aef1c02781fea257c53ce34afa76fda695cbdbb1654182c3fa6234859` |
| `fuzz/Cargo.lock` | `rand` | `c9078cd95c2efa6ee858ff62a2e15028b13d0f2ab160e445b8c8d1c01055d7bb` | `b2829b5886fe8139462167e4c85b870887a71d328f9c73ba75df7b775bef1775` |
| `fuzz/Cargo.lock` | `rustc-hash` | `49a07189241b48374545c76dcbcbeac72c2edf8b0ec5d2c0288bf1ad13fa3ff2` | `6f9e42de49b599378cf872f95043e1d80fff873b2c35ee4c0b4f94e9a1622580` |
| `fuzz/Cargo.lock` | `rustls` | `a95c93f70afc519b67cab70ca1307ba8ce8947b7e8b4db8a63ebd65c8ebb50ca` | `45959734de94542636c4cd1c62a257f48a256c9ddfb35c86498146cd31eb28c0` |
| `fuzz/Cargo.lock` | `same-file` | `afd672b7bc199112cea28416b5801b7b1a45fdeff9c88fa6f9c1c8907763e439` | `-` |
| `fuzz/Cargo.lock` | `sanitization` | `df22d450b6b014e9a7a2fd78eafa0f13f04530c4f16bf608e2d114f693138b42` | `a696296a472c48038f2e8d6f66b4e04053395591a7be6092c8569f652d120e8a` |
| `fuzz/Cargo.lock` | `schannel` | `57e4f61dad1e8e07a37e83980476363b8de2ce66a092bbf4b4004ea6fd9f9e7e` | `06251ca7a361a9895e3783fa457b5fb95daf2d91d68e60181fbc38460a21054b` |
| `fuzz/Cargo.lock` | `serde` | `cf6619c8413e544f4ab6856a3d3edeeb01235d7d9f5f14e63a9ef4430896c639` | `07c41da2df7495eef0be132141b43cd15a5cd5213cde5d231912da8286250244` |
| `fuzz/Cargo.lock` | `serde_core` | `f0675e7acbab0b4949255b27bb0372e9b2589bee85f9202daf673f2c7879390f` | `bab36069f1aa12d6a4cdb5f6c21965d1414b3d5d97019c38508bd24c1a89f546` |
| `fuzz/Cargo.lock` | `serde_derive` | `1cc72675232dcd1a517dbd21f9ccd31dc743f001dd177d1310ca88bbf882a8b6` | `5b6a1e63ce41c1154c7b2374304852217ffafc652d5aba9c2376afc48704f68f` |
| `fuzz/Cargo.lock` | `serde_json` | `2ea66f87f8e73fb34c40f22ebfe15f2e82d2c65cfc48f4a8afde17e52d1d28e7` | `02426cff6f2dab2ebdcbc6c3c9ae95040941176151cf06133162d509dd96f8c9` |
| `fuzz/Cargo.lock` | `simd_cesu8` | `6c09499bb808da3a68a9fe16a2188ddc472e2a54853507eef02104332d63e2b4` | `c58e2c1674550a112687d49190b87bfcdd6e06b8784f8767a41196bc736c4685` |
| `fuzz/Cargo.lock` | `smallvec` | `39ac4b684c038f0449064be03e759429b862c074d0296877579c922606203ca0` | `af3c9aede6a85415509b4677fb3fa192d8ce24c04c33aa65b72c8e03193d9be1` |
| `fuzz/Cargo.lock` | `socket2` | `bbd300ddb7cf7a56afa6b63937d6adbfcd3232b6dd7f02c4bea7f38202dffe5e` | `225ac1eba8565fd965bfa27be18665d2fdd359961e5114036ac2db829be27db3` |
| `fuzz/Cargo.lock` | `spdx` | `63ad65ca3e731519e96b8272e1e39ffc76f105ff3f5b2df87bbc4bcb620e9feb` | `e28e2d60a60d245df2101db2c9f81f761bc60e811fd25fb52b644489b7921de7` |
| `fuzz/Cargo.lock` | `sync_wrapper` | `0fda72726a2c6d3312ecbdac705722d2dcb01644c5c857850b20b025e14d465d` | `0ade92cc827a108ae8755cc673259b16dbce834dfb0aa0cdf4900bd00e9e35a2` |
| `fuzz/Cargo.lock` | `thiserror` | `09872282f8886e5aa0ca6bdac3063a15b3fd9c192fe69a6e86a68aba9cdf7387` | `bb3759ab79c5fe45dff6fef53f9990124a08f9bb4823901088ced0b5d5bb5540` |
| `fuzz/Cargo.lock` | `thiserror-impl` | `362237c3841e382572b9014e0ca03bf7dfa260cb5002f3f8ea9396c813afb80a` | `eff80fdff409d7d8ef5250cab710cbc60ffa2650133b31ffe9284f81d146b5a7` |
| `fuzz/Cargo.lock` | `tokio` | `94b59d7e80fedc309217994de51d1dd132e3d05431ad5393fff9f9cc0b44343a` | `012929427cb24f6da2c2ecb9aeb13ae2ddbf38950bec4fcf638fb268ef2a3f5d` |
| `fuzz/Cargo.lock` | `tracing` | `a22b1894448041c771337fb039a73bc95989d7032f821919e3569660fc4bb6fa` | `3d8c67b3e69aa4d86a9d2542a8d2155c4448f4b33ede5c89fa7fdb0e758e1508` |
| `fuzz/Cargo.lock` | `tracing-core` | `815db9a2b13583cad4955830fac66c8a1127b9e52a32125f01122a662e60e55c` | `52509b77f1d9b1663514d369d459046cc7e75dad4eadcf99e9ef19c9c2723010` |
| `fuzz/Cargo.lock` | `walkdir` | `ae6e21847fe9acdd81a5946fc2f0fafd4a4fb160a538030f91ce9ec02ff4cef9` | `-` |
| `fuzz/Cargo.lock` | `wasm-bindgen` | `72d541e20fbc953cf9df87810aa2b34237938a48acba5bdd025156570d6c1f84` | `7fbe9ca472b5ebc074dc0514cc0b58f6a4f76b0c10211bc364a00a28d2f9b272` |
| `fuzz/Cargo.lock` | `wasm-bindgen-futures` | `c53628217a955eb7defe1b9370daf8c42ad60821ba649c71d56b7b98bcca079a` | `b9a3b947254e3beaa09f55931da46fb880c729be28b59e15f001133d57a394f9` |
| `fuzz/Cargo.lock` | `wasm-bindgen-macro` | `e6f54b22f2d71692f2509bf928fbba0129889c706b3217bbc078e4018cb3eb89` | `3ee079571be4de2404f705cdbfbbc843f1050dee9cfa4c73f9ef9b6242006454` |
| `fuzz/Cargo.lock` | `wasm-bindgen-macro-support` | `6c9d00809063d13bdf337fccd6f025bf96804dc81fea2b3e2cd53ace240246e1` | `8f5aaf5944ec009e75d44372e41b78f085beddc975b0590feff9a12ac9500099` |
| `fuzz/Cargo.lock` | `wasm-bindgen-shared` | `3bf62dc594140a70127575f06d978d8126b6db8aebfe5108ff8a6ad1322c99c2` | `e9c639bbff4bb39c73aed091fc1af01035bc3fe1906b5b32cac64e810e4745fe` |
| `fuzz/Cargo.lock` | `web-sys` | `e4783d35a9e5b3573e53b07c44ca312c792ca524652f747b439cd7d79f7ad0c7` | `21e6a1cc9b7ad98c04db0ba8791cf943b64c14c6ee2b92e65bdca4fe71ab8c5b` |
| `fuzz/Cargo.lock` | `winapi-util` | `826ce1ea12e812827bc9a3dbdb0ce0b5463599a643e4af0adaa532786abe2907` | `-` |
| `fuzz/Cargo.lock` | `windows-link` | `d1693b9fe7cdf6875001e4cd83f2aa8a069a87e6ca137d87704fb3b23914c6d0` | `babb5bf9ee6c60e9d924feabb5396b1937e97a09b1452d5e232d43d99c4989ed` |
| `fuzz/Cargo.lock` | `windows-sys` | `916410dfa049afc653715f77af3981f70748b0f900a4f70f4e7a050d8615ff02` | `1776aa1d2c1bbe348171904a9dbe08bc0013d094ffff1439e04db0d4d4e9d6c0` |
| `tests/reqwest-feature-unification/Cargo.lock` | `android_system_properties` | `-` | `7f46741b7763edffd5bffe73777504e988fee41ad812f6a2045ce3e1ecd9d78a` |
| `tests/reqwest-feature-unification/Cargo.lock` | `autocfg` | `d19f4ac3f1b6be2dfbb59e8ceb8c320e2f3814c97d604aa96a0c56fa81807633` | `bb5a6795f032c13a2cd9093f9c60736287ae6386b27814fd6ff331f3f0a2bd68` |
| `tests/reqwest-feature-unification/Cargo.lock` | `aws-lc-rs` | `98afc6f2adc77afe214193908c46eb80092ccd7b876750f8362d3444498a043a` | `0b7247b8065d5bc0c1cf365134281b1f895bba39ad7ef847f9455575e36d0219` |
| `tests/reqwest-feature-unification/Cargo.lock` | `aws-lc-sys` | `a28225d127bc54c03e66c384a431c50ccb9dac7f370560a165c958181c089971` | `3360aee524fc828579cc6ac01e4152bf71a5c4c79714baf92a6062e5b5b5acaa` |
| `tests/reqwest-feature-unification/Cargo.lock` | `base64-ng` | `2d732e918c11d366869aa315daecc267c7a8109d3e633169a2bb9062ef3d39e3` | `b71a1185ea21b7f86f31a6d7c53a20daa8b6724f60d2aedef23567e2a95cfa1a` |
| `tests/reqwest-feature-unification/Cargo.lock` | `cc` | `0ef64ebf19b78d8296a572813360d74919dd342990ca82decc76cb23e877fc33` | `203d42c00da50722b9bc37fdf7b1d2877039ea917a28d74d432e4f2576c7f5e2` |
| `tests/reqwest-feature-unification/Cargo.lock` | `cloud-sdk` | `791360fad7dc16b695b09b7ad55285553eb69ae0769eb689b399f6a704c55b33` | `c3ffc01965d32acb6f0b97d3b3dfdb283a9f9030ec3d7b8727e4c5d51c188380` |
| `tests/reqwest-feature-unification/Cargo.lock` | `cloud-sdk-reqwest` | `59349cdb4839e698e2a79f7f30f63910ee254c4800abfbfd4b60477e18c75b95` | `eeb74dbbe23c61a353f351b80ea23e6db8b4b2bca8a97bc23a63a21f245ede6a` |
| `tests/reqwest-feature-unification/Cargo.lock` | `cloud-sdk-sanitization` | `eb586f74a4c98bd99697167b78c1b7f1f58e251c8cffe7dc7c374277059270f7` | `a39e4a1c31bda2b6acf94f1baf4d8ba0dfd23c4002f21868493110ba20805e03` |
| `tests/reqwest-feature-unification/Cargo.lock` | `combine` | `9987e44631a4bbd6db6cdbdbb1f7894cb4d0ecb9a3e3bd029f97e4f17239eb4c` | `-` |
| `tests/reqwest-feature-unification/Cargo.lock` | `cpufeatures` | `38b0da151de64a891265bdb9313afc403f21a96fea0c6853b320f569c48d1d6c` | `ed580c03313da5b62caaa7c6f55a4968035898062518b839dc1d5b549ac48984` |
| `tests/reqwest-feature-unification/Cargo.lock` | `find-msvc-tools` | `2b8108e56a12dc77d6de44d376ad752c9a4fd8ef8f7c456c82cacd2a80162b44` | `0b06d022ce662c19035dbd9995e82852419e3e8efbf166519f7af0996c09ee28` |
| `tests/reqwest-feature-unification/Cargo.lock` | `fs_extra` | `e3e3eed4c27e4b213652fdfff26fd767ea56de7073a8f5980df7ff8189c8fc6a` | `-` |
| `tests/reqwest-feature-unification/Cargo.lock` | `getrandom` | `843866315605f1c040f87e605e7ba4784e0beea916a6beeab2947e0610477650` | `5ab312548369bb2c59df7ffc8fc2447e1da85423b3df5085d2a0f07d8e393a04` |
| `tests/reqwest-feature-unification/Cargo.lock` | `http` | `fd0c286140e67d9bc73221054f1c85ac5bc1171e9e911912a340c6cc4ff2535c` | `08b5b3f088b5a705eb6eb5c78cec76dd3f3a4ef97acc8ac35a7800d2d7a51f5f` |
| `tests/reqwest-feature-unification/Cargo.lock` | `hyper` | `e048c1962465cd10b2a98144d8e4dff49000827ffaf29dd43dcbac9a77067b9b` | `8b949a57fd39e69803c5f9637e452cf4682de220ec037fd58e5b098f2b6c975a` |
| `tests/reqwest-feature-unification/Cargo.lock` | `hyper-rustls` | `bc2e27c0b6196076ed4ef42f4fc6f709d497e7410391cb939a97fbb81174480c` | `d27085a216b3f9addb87e43adb51482e4ca33b9e23da82c98db1b26cc1c94199` |
| `tests/reqwest-feature-unification/Cargo.lock` | `hyper-util` | `f5270bf213417c65ea8539e2d223b0d22e33df2862a6743696bae0667e9dba71` | `e32eda214ca79cebcef2ba4ba306cc3e4b667979e04a7a9e223a918b7b04cb9e` |
| `tests/reqwest-feature-unification/Cargo.lock` | `indexmap` | `31ff0440815941096dbb054f19b6e710913d92ab0e9c0cf9dc1555a1d93f46e3` | `4923179d8381054747dab6e7afc889533fe950d30ff5df66f3930bfc00180461` |
| `tests/reqwest-feature-unification/Cargo.lock` | `ipconfig` | `ee0c3950aaca1499cdbbf72765817b567558d801b4f3d5dbcd08e1ba24107ee2` | `aa886068ff668c628e1a395280df5f8f2177811bbfa05759fe648bcb027cb940` |
| `tests/reqwest-feature-unification/Cargo.lock` | `jni` | `6278768fe72271641e54b0fe1203a8e11c689a1aed7815ee5ddf1a5b88ffb563` | `c0d240c4486635a43249be3925e136194c68656c17e66aaedeb5b5f43e7136ed` |
| `tests/reqwest-feature-unification/Cargo.lock` | `jni-macros` | `4776df8be2195577ae50279466b303765e78b9c7207510ece06f323916f9d215` | `68c4f9c55aea41853b25cb6d87c18911bdc2e896ed60c7f89ecc78a93e82cebd` |
| `tests/reqwest-feature-unification/Cargo.lock` | `jobserver` | `84220a40104a9a349f8dc38b48f8ece5e6f88a8d3de5996facff43f93f70cbfc` | `de0c7cda0843fe2641bd8ea9593f8d03c26635e6ebc04674bfcc50d4c9413428` |
| `tests/reqwest-feature-unification/Cargo.lock` | `js-sys` | `13755355a0526660bd132f8df3d277cb1cb9db5d4c1b1677d9c401ea2dbca846` | `814afce07b24b71d4d32e88ec943f1b405888b7e56d1b95577ebe822b73058f8` |
| `tests/reqwest-feature-unification/Cargo.lock` | `libc` | `bcadc804972ac7d62830e7c820799ddcd64526da665ecf587e3a4dfcec14b694` | `c60b587c1148c80101197dff468c90632d4ea62b27a29b3191eb010c243ca69c` |
| `tests/reqwest-feature-unification/Cargo.lock` | `memchr` | `6624c8600c3a23ade71d7875463d997dcde6da1724d789a19d2ff80e39817e68` | `cd4f5b0bfc5867ba0bb63cc205f670893b0697e1bb3553b25fea17c06edec007` |
| `tests/reqwest-feature-unification/Cargo.lock` | `mio` | `765df8acc3b55718b40983f8e5d8ad674c2cf3759d8a5597456818d9dace1d58` | `c65dd7233ff3cc2d37fa7e8c732ecc88c1a5736ddec323bbe9e2debf06f8cdd1` |
| `tests/reqwest-feature-unification/Cargo.lock` | `parking_lot_core` | `db91a0ef3cb0f2a49e901777775f11a433d65220ceacc15ab5331b27c6befe1b` | `e30a492c18f2c3d3124c7db0be0a041f2c2af71eb5b1e586ede70ea8e59f9dd9` |
| `tests/reqwest-feature-unification/Cargo.lock` | `pin-project-lite` | `d1f10a73468eaf88f60b6fa4f7152720b21c4ab35a350ebd3f48155d728f9e24` | `b6c80f44c50f7036bace39fde03d8e55460dd7bbcabe59d3427810c0349af94a` |
| `tests/reqwest-feature-unification/Cargo.lock` | `quinn-proto` | `643856cb0ac5abd515fb0454f80570db9a97c985e2c1643511e646230e09c960` | `357c439ea7bc2e1c41d3929a2ede2b870d82f62a7e82e3d86d3ccb8074517639` |
| `tests/reqwest-feature-unification/Cargo.lock` | `r-efi` | `2cd4367bb09f15703f65b29e5b3d3d65d0459a751a182c05301c8c3aad8b205e` | `852cbd2aef1c02781fea257c53ce34afa76fda695cbdbb1654182c3fa6234859` |
| `tests/reqwest-feature-unification/Cargo.lock` | `rand` | `c9078cd95c2efa6ee858ff62a2e15028b13d0f2ab160e445b8c8d1c01055d7bb` | `b2829b5886fe8139462167e4c85b870887a71d328f9c73ba75df7b775bef1775` |
| `tests/reqwest-feature-unification/Cargo.lock` | `rustc-hash` | `49a07189241b48374545c76dcbcbeac72c2edf8b0ec5d2c0288bf1ad13fa3ff2` | `6f9e42de49b599378cf872f95043e1d80fff873b2c35ee4c0b4f94e9a1622580` |
| `tests/reqwest-feature-unification/Cargo.lock` | `rustls` | `a95c93f70afc519b67cab70ca1307ba8ce8947b7e8b4db8a63ebd65c8ebb50ca` | `45959734de94542636c4cd1c62a257f48a256c9ddfb35c86498146cd31eb28c0` |
| `tests/reqwest-feature-unification/Cargo.lock` | `same-file` | `afd672b7bc199112cea28416b5801b7b1a45fdeff9c88fa6f9c1c8907763e439` | `-` |
| `tests/reqwest-feature-unification/Cargo.lock` | `sanitization` | `df22d450b6b014e9a7a2fd78eafa0f13f04530c4f16bf608e2d114f693138b42` | `a696296a472c48038f2e8d6f66b4e04053395591a7be6092c8569f652d120e8a` |
| `tests/reqwest-feature-unification/Cargo.lock` | `schannel` | `57e4f61dad1e8e07a37e83980476363b8de2ce66a092bbf4b4004ea6fd9f9e7e` | `06251ca7a361a9895e3783fa457b5fb95daf2d91d68e60181fbc38460a21054b` |
| `tests/reqwest-feature-unification/Cargo.lock` | `serde` | `cf6619c8413e544f4ab6856a3d3edeeb01235d7d9f5f14e63a9ef4430896c639` | `07c41da2df7495eef0be132141b43cd15a5cd5213cde5d231912da8286250244` |
| `tests/reqwest-feature-unification/Cargo.lock` | `serde_core` | `f0675e7acbab0b4949255b27bb0372e9b2589bee85f9202daf673f2c7879390f` | `bab36069f1aa12d6a4cdb5f6c21965d1414b3d5d97019c38508bd24c1a89f546` |
| `tests/reqwest-feature-unification/Cargo.lock` | `serde_derive` | `1cc72675232dcd1a517dbd21f9ccd31dc743f001dd177d1310ca88bbf882a8b6` | `5b6a1e63ce41c1154c7b2374304852217ffafc652d5aba9c2376afc48704f68f` |
| `tests/reqwest-feature-unification/Cargo.lock` | `simd_cesu8` | `6c09499bb808da3a68a9fe16a2188ddc472e2a54853507eef02104332d63e2b4` | `c58e2c1674550a112687d49190b87bfcdd6e06b8784f8767a41196bc736c4685` |
| `tests/reqwest-feature-unification/Cargo.lock` | `smallvec` | `39ac4b684c038f0449064be03e759429b862c074d0296877579c922606203ca0` | `af3c9aede6a85415509b4677fb3fa192d8ce24c04c33aa65b72c8e03193d9be1` |
| `tests/reqwest-feature-unification/Cargo.lock` | `socket2` | `bbd300ddb7cf7a56afa6b63937d6adbfcd3232b6dd7f02c4bea7f38202dffe5e` | `225ac1eba8565fd965bfa27be18665d2fdd359961e5114036ac2db829be27db3` |
| `tests/reqwest-feature-unification/Cargo.lock` | `sync_wrapper` | `0fda72726a2c6d3312ecbdac705722d2dcb01644c5c857850b20b025e14d465d` | `0ade92cc827a108ae8755cc673259b16dbce834dfb0aa0cdf4900bd00e9e35a2` |
| `tests/reqwest-feature-unification/Cargo.lock` | `thiserror` | `09872282f8886e5aa0ca6bdac3063a15b3fd9c192fe69a6e86a68aba9cdf7387` | `bb3759ab79c5fe45dff6fef53f9990124a08f9bb4823901088ced0b5d5bb5540` |
| `tests/reqwest-feature-unification/Cargo.lock` | `thiserror-impl` | `362237c3841e382572b9014e0ca03bf7dfa260cb5002f3f8ea9396c813afb80a` | `eff80fdff409d7d8ef5250cab710cbc60ffa2650133b31ffe9284f81d146b5a7` |
| `tests/reqwest-feature-unification/Cargo.lock` | `tokio` | `dbd092a0663ce03132713f55556523f4fba38f1bad6f53102fcafb4c7b0d4615` | `32f04ae3b984ca6da44652554ea08534d9fab4da8e57462f6b95536348e392f4` |
| `tests/reqwest-feature-unification/Cargo.lock` | `tracing` | `a22b1894448041c771337fb039a73bc95989d7032f821919e3569660fc4bb6fa` | `3d8c67b3e69aa4d86a9d2542a8d2155c4448f4b33ede5c89fa7fdb0e758e1508` |
| `tests/reqwest-feature-unification/Cargo.lock` | `tracing-core` | `815db9a2b13583cad4955830fac66c8a1127b9e52a32125f01122a662e60e55c` | `52509b77f1d9b1663514d369d459046cc7e75dad4eadcf99e9ef19c9c2723010` |
| `tests/reqwest-feature-unification/Cargo.lock` | `uuid` | `96cbd0a884648b470a520925892490b8e9deb3eb58540b0ba02f7978a0aaa99c` | `76082de77f7bb7553c3624088d1d2c13ad5f9e85c814edf251d89d2d1a0ca23f` |
| `tests/reqwest-feature-unification/Cargo.lock` | `walkdir` | `ae6e21847fe9acdd81a5946fc2f0fafd4a4fb160a538030f91ce9ec02ff4cef9` | `-` |
| `tests/reqwest-feature-unification/Cargo.lock` | `wasm-bindgen` | `72d541e20fbc953cf9df87810aa2b34237938a48acba5bdd025156570d6c1f84` | `7fbe9ca472b5ebc074dc0514cc0b58f6a4f76b0c10211bc364a00a28d2f9b272` |
| `tests/reqwest-feature-unification/Cargo.lock` | `wasm-bindgen-futures` | `c53628217a955eb7defe1b9370daf8c42ad60821ba649c71d56b7b98bcca079a` | `b9a3b947254e3beaa09f55931da46fb880c729be28b59e15f001133d57a394f9` |
| `tests/reqwest-feature-unification/Cargo.lock` | `wasm-bindgen-macro` | `e6f54b22f2d71692f2509bf928fbba0129889c706b3217bbc078e4018cb3eb89` | `3ee079571be4de2404f705cdbfbbc843f1050dee9cfa4c73f9ef9b6242006454` |
| `tests/reqwest-feature-unification/Cargo.lock` | `wasm-bindgen-macro-support` | `6c9d00809063d13bdf337fccd6f025bf96804dc81fea2b3e2cd53ace240246e1` | `8f5aaf5944ec009e75d44372e41b78f085beddc975b0590feff9a12ac9500099` |
| `tests/reqwest-feature-unification/Cargo.lock` | `wasm-bindgen-shared` | `3bf62dc594140a70127575f06d978d8126b6db8aebfe5108ff8a6ad1322c99c2` | `e9c639bbff4bb39c73aed091fc1af01035bc3fe1906b5b32cac64e810e4745fe` |
| `tests/reqwest-feature-unification/Cargo.lock` | `web-sys` | `e4783d35a9e5b3573e53b07c44ca312c792ca524652f747b439cd7d79f7ad0c7` | `21e6a1cc9b7ad98c04db0ba8791cf943b64c14c6ee2b92e65bdca4fe71ab8c5b` |
| `tests/reqwest-feature-unification/Cargo.lock` | `winapi-util` | `826ce1ea12e812827bc9a3dbdb0ce0b5463599a643e4af0adaa532786abe2907` | `-` |
| `tests/reqwest-feature-unification/Cargo.lock` | `windows-link` | `d1693b9fe7cdf6875001e4cd83f2aa8a069a87e6ca137d87704fb3b23914c6d0` | `babb5bf9ee6c60e9d924feabb5396b1937e97a09b1452d5e232d43d99c4989ed` |
| `tests/reqwest-feature-unification/Cargo.lock` | `windows-registry` | `49243dc1efd9a67d98fb62bb6e97df98bb0adb32a330e7cba5217d04f40a45bf` | `f7969ac95ae2dd1d9df4004280600971a7b54dd1870516667cdcecd0805287c1` |
| `tests/reqwest-feature-unification/Cargo.lock` | `windows-result` | `f80c2a61f7fb604ca7efd7506d5f17ba851a2bcc87700f96541c850a63084d92` | `87aeea74f6d236301cfee943e0803a97b5b3bcfe88b09f3d8b05ea9d2f3ee522` |
| `tests/reqwest-feature-unification/Cargo.lock` | `windows-strings` | `addbbcea353cfc0d37d68cf448f7fe8a1f0a1ade65abd0907ef235b863fdb226` | `d07724dc25b999c4d476135ffe110d9b2a7b08b25bcd823f931b6fb9d298f763` |
| `tests/reqwest-feature-unification/Cargo.lock` | `windows-sys` | `916410dfa049afc653715f77af3981f70748b0f900a4f70f4e7a050d8615ff02` | `1776aa1d2c1bbe348171904a9dbe08bc0013d094ffff1439e04db0d4d4e9d6c0` |
| `tools/prepared-coverage-check/Cargo.lock` | `autocfg` | `d19f4ac3f1b6be2dfbb59e8ceb8c320e2f3814c97d604aa96a0c56fa81807633` | `bb5a6795f032c13a2cd9093f9c60736287ae6386b27814fd6ff331f3f0a2bd68` |
| `tools/prepared-coverage-check/Cargo.lock` | `hashlink` | `f6ef2a1602e7bec356e15e9cd48f7194ab26e4d981a592a828c27211319e2a44` | `0d9501d3fb6352e90dee7614443126cdec823108a0a1a51d3703c7e6df7dacf1` |
| `tools/prepared-coverage-check/Cargo.lock` | `thiserror` | `09872282f8886e5aa0ca6bdac3063a15b3fd9c192fe69a6e86a68aba9cdf7387` | `bb3759ab79c5fe45dff6fef53f9990124a08f9bb4823901088ced0b5d5bb5540` |
| `tools/prepared-coverage-check/Cargo.lock` | `thiserror-impl` | `04b755c80d125fbe3eec5345ebd7a95086ed03ed9d4e7f4a81e26f7f22a5fbf1` | `e7cffb4f42463b0f8e58a96e4b11a0fa1e5e3579950186530d2c22f4c7b8a7eb` |

## v1.1.3

[Complete lockfile review at the signed tag](https://github.com/valkyoth/cloud-sdk/blob/v1.1.3/docs/DEPENDENCY_REVIEW.md#v113).

## v1.1.2

[Complete lockfile review at the signed tag](https://github.com/valkyoth/cloud-sdk/blob/v1.1.2/docs/DEPENDENCY_REVIEW.md#v112).

## v1.1.1

[Complete review at the signed release](https://github.com/valkyoth/cloud-sdk/blob/v1.1.1/docs/DEPENDENCY_REVIEW.md#v111).

## crates.io Commit 19 Base64 Admission

Reviewed 2026-09-26. The crates.io `alloc` feature admits existing exact default-disabled `base64-ng 2.0.4`; no new registry version, native build or std/runtime feature.
Protected OIDC preflight uses its constant-work URL-safe unpadded scalar decoder with bounded, cleared scratch. JSON parsing is not constant-time; decoding is not signature authentication.
The default no_std graph is unchanged. Only the provider edge is added; default/alloc/MSRV, advisory/license and SBOM checks qualify it. The verifier follow-up belongs to Commit 20.

## crates.io Commit 18 Parser Admission

Reviewed 2026-09-25. Publish metadata promotes existing exact `semver 1.0.28`
from dev-only oracle to optional runtime parser and adds exact `spdx 0.13.5`
with default features disabled. Both edges belong only to the crates.io
provider's opt-in `alloc` feature. Its default graph remains empty of these
parsers, networking, TLS and OS dependencies. SemVer remains MIT/Apache-2.0;
SPDX is Apache-2.0, MSRV 1.85, and supports no_std allocation without its
`std`, `text` or `detection` features. Its sole selected dependency is the
already locked `smallvec 1.16.1`; no new build script or native code is selected.

SPDX registry archive checksum:
`081670c233dfbed55690cc0cd38424e0e24ac1b2673d0b408b3f7b684738dfa9`.
Inputs are public license expressions/requirements bounded to 1024 bytes,
inside the separately bounded metadata parser. Dependency parsing does not
handle credentials. Library parser allocations may abort on OOM; external
resource limits and supervision remain necessary. This avoids inventing an
SPDX expression grammar or replacing the established SemVer parser. The
std-only Cargo platform parser was not admitted; the bounded conservative cfg
profile and its limitations are documented in [the publish policy](CRATESIO_PUBLISH_POLICY.md).
Lockfile/SBOM, license/advisory, isolated alloc/default, MSRV and adversarial
parser checks are required for this checkpoint.

The live direct-pin query also detected `rustls-platform-verifier 0.7.1`.
The existing reviewed `0.7.0` remains pinned in this publication-only checkpoint:
the new patch changes platform hostname normalization and advances the Android
helper to `0.2.0`. Admission/target qualification is explicitly pending in
Commit 20, not silently approved by the new parser admission or represented as
a passing freshness result. The other exact direct pins were current in this
query, including the newly admitted parser.

## v0.24.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.24.0/docs/DEPENDENCY_REVIEW_0.24.0.md)
## v0.32.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.32.0/docs/DEPENDENCY_REVIEW_0.32.0.md)
## v0.33.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.33.0/docs/DEPENDENCY_REVIEW_0.33.0.md)
## v0.34.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.34.0/docs/DEPENDENCY_REVIEW_0.34.0.md)
## v0.35.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.35.0/docs/DEPENDENCY_REVIEW_0.35.0.md)
## v0.36.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.36.0/docs/DEPENDENCY_REVIEW_0.36.0.md)
## v0.37.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.37.0/docs/DEPENDENCY_REVIEW_0.37.0.md)
## v0.38.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.38.0/docs/DEPENDENCY_REVIEW_0.38.0.md)
## v0.39.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.39.0/docs/DEPENDENCY_REVIEW_0.39.0.md)
## v0.40.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.40.0/docs/DEPENDENCY_REVIEW_0.40.0.md)
## v0.41.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.41.0/docs/DEPENDENCY_REVIEW_0.41.0.md)
## v0.42.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.42.0/docs/DEPENDENCY_REVIEW_0.42.0.md)
## v0.43.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.43.0/docs/DEPENDENCY_REVIEW_0.43.0.md)
## v0.44.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.44.0/docs/DEPENDENCY_REVIEW_0.44.0.md)
## v0.45.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.45.0/docs/DEPENDENCY_REVIEW_0.45.0.md)
## v0.46.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.46.0/docs/DEPENDENCY_REVIEW_0.46.0.md)
## v0.47.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.47.0/docs/DEPENDENCY_REVIEW_0.47.0.md)
## v0.48.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.48.0/docs/DEPENDENCY_REVIEW_0.48.0.md)
## v0.49.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.49.0/docs/DEPENDENCY_REVIEW_0.49.0.md)
## v0.50.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.50.0/docs/DEPENDENCY_REVIEW_0.50.0.md)
## v0.51.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.51.0/docs/DEPENDENCY_REVIEW_0.51.0.md)
## v0.52.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.52.0/docs/DEPENDENCY_REVIEW_0.52.0.md)
## v0.53.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.53.0/docs/DEPENDENCY_REVIEW_0.53.0.md)
## v0.54.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.54.0/docs/DEPENDENCY_REVIEW_0.54.0.md)
## v0.55.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.55.0/docs/DEPENDENCY_REVIEW_0.55.0.md)
## v0.56.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.56.0/docs/DEPENDENCY_REVIEW_0.56.0.md)
## v0.57.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.57.0/docs/DEPENDENCY_REVIEW_0.57.0.md)
## v0.58.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.58.0/docs/DEPENDENCY_REVIEW_0.58.0.md)
## v0.59.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.59.0/docs/DEPENDENCY_REVIEW_0.59.0.md)
## v0.60.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.60.0/docs/DEPENDENCY_REVIEW_0.60.0.md)
## v0.61.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.61.0/docs/DEPENDENCY_REVIEW_0.61.0.md)
## v0.62.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.62.0/docs/DEPENDENCY_REVIEW_0.62.0.md)
## v0.63.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.63.0/docs/DEPENDENCY_REVIEW_0.63.0.md)
## v0.64.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.64.0/docs/DEPENDENCY_REVIEW_0.64.0.md)
## v0.65.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.65.0/docs/DEPENDENCY_REVIEW_0.65.0.md)
## v0.66.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.66.0/docs/DEPENDENCY_REVIEW_0.66.0.md)
## v0.67.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.67.0/docs/DEPENDENCY_REVIEW_0.67.0.md)
## v0.68.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.68.0/docs/DEPENDENCY_REVIEW_0.68.0.md)
## v0.69.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.69.0/docs/DEPENDENCY_REVIEW_0.69.0.md)
## v0.70.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.70.0/docs/DEPENDENCY_REVIEW_0.70.0.md)
## v0.71.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.71.0/docs/DEPENDENCY_REVIEW_0.71.0.md)
## v0.72.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.72.0/docs/DEPENDENCY_REVIEW_0.72.0.md)
## v0.73.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.73.0/docs/DEPENDENCY_REVIEW_0.73.0.md)
## v0.74.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.74.0/docs/DEPENDENCY_REVIEW_0.74.0.md)
## v0.75.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.75.0/docs/DEPENDENCY_REVIEW_0.75.0.md)
## v0.76.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.76.0/docs/DEPENDENCY_REVIEW_0.76.0.md)
## v0.77.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.77.0/docs/DEPENDENCY_REVIEW_0.77.0.md)
## v0.78.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.78.0/docs/DEPENDENCY_REVIEW_0.78.0.md)
## v0.79.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.79.0/docs/DEPENDENCY_REVIEW_0.79.0.md)
## v0.80.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.80.0/docs/DEPENDENCY_REVIEW_0.80.0.md)
## v0.81.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.81.0/docs/DEPENDENCY_REVIEW_0.81.0.md)
## v0.82.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.82.0/docs/DEPENDENCY_REVIEW_0.82.0.md)
## v0.83.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.83.0/docs/DEPENDENCY_REVIEW_0.83.0.md)
## v0.84.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.84.0/docs/DEPENDENCY_REVIEW_0.84.0.md)
## v0.85.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.85.0/docs/DEPENDENCY_REVIEW_0.85.0.md)
## v0.86.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.86.0/docs/DEPENDENCY_REVIEW_0.86.0.md)
## v0.87.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.87.0/docs/DEPENDENCY_REVIEW_0.87.0.md)
## v0.88.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.88.0/docs/DEPENDENCY_REVIEW_0.88.0.md)
## v0.89.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.89.0/docs/DEPENDENCY_REVIEW_0.89.0.md)
## v0.90.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.90.0/docs/DEPENDENCY_REVIEW_0.90.0.md)
## v0.91.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.91.0/docs/DEPENDENCY_REVIEW_0.91.0.md)
## v0.92.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.92.0/docs/DEPENDENCY_REVIEW_0.92.0.md)
## v0.93.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.93.0/docs/DEPENDENCY_REVIEW_0.93.0.md)
## v0.94.0
**Full snapshot:** [signed-tag source](https://github.com/valkyoth/cloud-sdk/blob/v0.94.0/docs/DEPENDENCY_REVIEW_0.94.0.md)
## v0.95.0
Status: release candidate; pentest and final retest passed.
### Result
v0.95 adds one exact Unix-only development dependency: `rustix 1.1.4` with
only `fs`, `process`, and `std`. The ignored live integration harness uses its
safe descriptor API for `NOFOLLOW`, `CLOEXEC`, and effective-user ownership
checks. This edge is absent from published normal dependencies, every default
graph, non-Unix targets, and the provider's `no_std` library surface. It adds
no first-party unsafe code, native build, network client, runtime, clock,
randomness, or secret-store edge.
The harness otherwise reuses the already admitted optional reqwest/rustls
Basic transport, first-party sanitization boundary, client workspace, and
strict Robot decoder. The admission rationale and alternatives are recorded in
[`dependency-admission-rustix.md`](dependency-admission-rustix.md).
The optional non-FIPS graph remains exactly `aws-lc-rs 1.18.0`,
`aws-lc-sys 0.44.0`, and `http-body-util 0.1.5`. FIPS packages and features
remain absent and deferred to Brynja. All ordinary first-party crate defaults
remain empty, and `cloud-sdk-hetzner` has no transport dependency.
### Lockfile Changes
| Package | Previous | v0.95 | Review |
| --- | --- | --- | --- |
| `cloud-sdk` | `0.94.0` | `0.95.0` | Advance the internal facade for the public Robot checkpoint. |
| `errno` | `-` | `0.3.14` | Target-specific transitive OS-error support for the Unix-only `rustix` development edge. |
| `linux-raw-sys` | `-` | `0.12.1` | Generated Linux syscall constants used by `rustix`; no first-party direct use. |
| `ovhcloud-v2-probe` | `0.94.0` | `0.95.0` | Advance the excluded workspace probe identity only. |
| `rustix` | `-` | `1.1.4` | Exact safe descriptor and effective-user API for the ignored Unix live harness only. |
### Workspace Version Changes
| Package | Published | v0.95 | Change | Publish |
| --- | --- | --- | --- | --- |
| `cloud-sdk` | `0.90.0` | `0.95.0` | cumulative core code | yes |
| `cloud-sdk-hetzner` | `0.45.0` | `0.46.0` | cumulative Robot code and live evidence | yes |
| `cloud-sdk-reqwest` | `0.35.3` | `0.36.0` | accumulated transport code and dependency updates | yes |
| `cloud-sdk-sanitization` | `0.19.0` | `0.19.0` | unchanged | no |
| `cloud-sdk-testkit` | `0.30.5` | `0.31.0` | accumulated regression code | yes |
The release tool must publish exactly the four selected crates in dependency
order and must exclude sanitization, fuzzing, internal tools, isolated tests,
the OVHcloud probe, and retired provider-specific helper crates. Cargo Deny,
RustSec, package, feature-unification, platform, freshness, and complete SPDX
SBOM gates remain mandatory before publication.
## v0.96.0
No dependency or feature edge changed. Lockfile identities advanced
`cloud-sdk` and the unpublished probe from `0.95.0` to `0.96.0`; only
provider request code accumulated and no crate was published.
## v0.97.0
No third-party package, feature, target, build-script, or default edge changed.
Lockfile identities advanced `cloud-sdk` and the unpublished probe from
`0.96.0` to `0.97.0`; metadata and link-local code accumulated for v0.100.
## v0.98.0
No third-party version or feature name changed. `cloud-sdk` and the unpublished
probe advance from `0.97.0` to `0.98.0`. Existing optional reqwest
dependencies move under the exact Linux, Windows, macOS, and FreeBSD target
predicate so unsupported targets reach a crate-owned diagnostic before
third-party compilation. The all-target build-script inventory is pinned;
bundled `aws-lc-sys 0.44.0` remains the admitted native crypto implementation,
conditional `ring 0.17.14` remains reviewed, and FIPS remains absent.
The reqwest `std` marker no longer forces `cloud-sdk/std`; applications needing
the core std integrations enable that core feature explicitly.
| Package | Previous | v0.98 | Review |
| --- | --- | --- | --- |
| `cloud-sdk` | `0.97.0` | `0.98.0` | Advance the internal milestone identity. |
| `ovhcloud-v2-probe` | `0.97.0` | `0.98.0` | Advance the unpublished probe identity only. |
## v0.99.0
Exact default-disabled `saphyr 0.0.12` and `saphyr-parser 0.0.12` support the
unpublished bounded YAML workflow checker. They have no published, native,
network, credential, or runtime edge. Nothing publishes at this milestone.
| Package | Previous | v0.99 | Review |
| --- | --- | --- | --- |
| `cloud-sdk` | `0.98.0` | `0.99.0` | Advance the internal milestone identity. |
| `ovhcloud-v2-probe` | `0.98.0` | `0.99.0` | Advance the excluded probe identity only. |
| `saphyr` | `-` | `0.0.12` | Exact YAML 1.2 parser in the unpublished workflow-policy checker only; default encoding disabled. |
| `saphyr-parser` | transitive | `0.0.12` | Exact direct pre-DOM event parser; no publishable edge. |
## v0.100.0
No third-party package or feature changed. Credential-free mutation tests are
repository-only and add no runtime, credential, network, build-script, or
package edge. Sanitization remains unchanged; optional AWS-LC remains non-FIPS.
| Package | Previous | v0.100 | Review |
| --- | --- | --- | --- |
| `cloud-sdk` | `0.99.0` | `0.100.0` | Advance the public facade checkpoint. |
| `cloud-sdk-hetzner` | `0.46.0` | `0.47.0` | Publish accumulated request, metadata, and qualification code. |
| `cloud-sdk-reqwest` | `0.36.0` | `0.37.0` | Publish accumulated target and link-local transport code. |
| `cloud-sdk-testkit` | `0.31.0` | `0.31.1` | Dependency-only facade update. |
| `ovhcloud-v2-probe` | `0.99.0` | `0.100.0` | Advance excluded inherited workspace identity only. |
## v1.0.0
No resolved dependency, feature, target, build-script, or default edge changed for the stable tag.
| Package | Previous | Current | Review |
| --- | --- | --- | --- |
| `cloud-sdk` | `0.100.0` | `1.0.0` | Stable promotion; direct third-party requirements become exact. |
| `cloud-sdk-hetzner` | `0.47.0` | `1.0.0` | Stable promotion; direct third-party requirements become exact. |
| `cloud-sdk-reqwest` | `0.37.0` | `1.0.0` | Stable promotion; transport requirements become exact. |
| `cloud-sdk-sanitization` | `0.19.0` | `1.0.0` | Stable promotion; sanitization requirement becomes exact. |
| `cloud-sdk-testkit` | `0.31.1` | `1.0.0` | Stable metadata promotion. |
| `ovhcloud-v2-probe` | `0.100.0` | `1.0.0` | Excluded inherited identity only. |
## v1.1.0

The complete four-lockfile admission and crates.io implementation history remain
in the [published v1.1.0 digest](https://github.com/valkyoth/cloud-sdk/blob/v1.1.0/docs/DEPENDENCY_REVIEW.md#v110).
This bounded digest retains current maintenance evidence above; historical
checksums and acceptance records are preserved at that immutable release tag.
