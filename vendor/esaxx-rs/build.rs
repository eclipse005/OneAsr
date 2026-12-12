#[cfg(feature = "cpp")]
fn main() {
    let mut build = cc::Build::new();
    build.cpp(true);
    // MSVC 默认支持所需的 C++11 特性，不接受 -std=c++11。
    if !build.get_compiler().is_like_msvc() {
        build.flag("-std=c++11");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        build.flag("-stdlib=libc++");
    }
    build.file("src/esaxx.cpp").include("src").compile("esaxx");
}

#[cfg(not(feature = "cpp"))]
fn main() {}
