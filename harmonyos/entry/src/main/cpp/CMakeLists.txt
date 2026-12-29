cmake_minimum_required(VERSION 3.16)
project(Winc)
if(DEFINED PACKAGE_FIND_FILE)
    include(${PACKAGE_FIND_FILE})
endif()

get_filename_component(WINC_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../../../.." ABSOLUTE)
find_program(CARGO cargo HINTS "$ENV{HOME}/.cargo/bin" REQUIRED)
set(RUST_TARGET aarch64-unknown-linux-ohos)
set(RUST_LIB "${WINC_ROOT}/target/${RUST_TARGET}/release/libwinc_ohos.a")
# Cargo 跟踪共享 crate 和 include_str! 引用的示例文件。
add_custom_target(winc_ohos
    COMMAND "${CARGO}" build --locked --release -p winc-ohos --target ${RUST_TARGET} --target-dir "${WINC_ROOT}/target"
    WORKING_DIRECTORY "${WINC_ROOT}"
    BYPRODUCTS "${RUST_LIB}"
    VERBATIM)

add_library(entry SHARED napi_init.cpp)
add_dependencies(entry winc_ohos)
target_compile_features(entry PRIVATE cxx_std_17)
target_link_libraries(entry PRIVATE "${RUST_LIB}" libace_napi.z.so libhilog_ndk.z.so libnative_window.so libnative_buffer.so)
