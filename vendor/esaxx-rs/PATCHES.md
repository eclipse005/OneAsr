# esaxx-rs 0.1.10

来源为 crates.io 的 `esaxx-rs-0.1.10.crate`，SHA-256 为 `d817e038c30374a4bcb22f94d0a8a0e216958d4c3dcde369b1439fec4bdda6e6`。
保留上游源码、许可证和说明，省去示例、基准、测试数据及对应开发依赖。

删除 build.rs 中两处强制静态 CRT 的调用。让 cc 根据目标的 crt-static
特性选择运行库，避免 Windows 默认动态 CRT 与 LIBCMT 混用导致 LNK4098。
上游移除强制选项后可撤掉工作区补丁。

合并两条 C++ 构建路径，按目标平台保留 macOS 的 libc++，仅向非 MSVC 风格编译器传入 -std=c++11，避免 D9002。
