cmake_minimum_required(VERSION 3.16)
project(Winc)
if(DEFINED PACKAGE_FIND_FILE)
    include(${PACKAGE_FIND_FILE})
endif()

# Hvigor 在 PreBuild 前构建 Rust 静态库与随包的辅助程序。
get_filename_component(WINC_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../../../.." ABSOLUTE)
set(RUST_LIB "${WINC_ROOT}/target/aarch64-unknown-linux-ohos/release/libwinc_ohos.a")
add_library(entry SHARED napi_init.cpp)
target_compile_features(entry PRIVATE cxx_std_17)
target_link_libraries(entry PRIVATE "${RUST_LIB}" libace_napi.z.so libhilog_ndk.z.so libnative_window.so libnative_buffer.so)
