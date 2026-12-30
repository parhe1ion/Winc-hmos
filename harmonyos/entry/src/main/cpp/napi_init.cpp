/*
 * Copyright (c) 2026 Huawei Device Co., Ltd.
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 *
 * Winc-hmos 于 2026-12-30 修改此文件，通过 N-API 连接鸿蒙窗口、输入事件与 CPUI。
 */

#include <napi/native_api.h>
#include <hilog/log.h>
#include <native_buffer/native_buffer.h>
#include <native_window/external_window.h>
#include <chrono>
#include <cstring>
#include <string>
#include <poll.h>
#include <unistd.h>

extern "C" const uint32_t *winc_draw(uint32_t width, uint32_t height, float density);
extern "C" bool winc_dispatch(const char *data, size_t len);
extern "C" const char *winc_state();
extern "C" void winc_release();

namespace {
constexpr const char *TAG = "WincCPUI";

// 每个页面持有一个窗口。绑定、绘制、释放均由 ArkUI 的 UI 线程调用。
struct Surface {
    OHNativeWindow *window = nullptr;
    uint64_t id = 0;
    int32_t width = 0;
    int32_t height = 0;
    float density = 1;
};
thread_local Surface surface;

bool CopyFrame(OHNativeWindowBuffer *buffer, const uint32_t *pixels)
{
    const int32_t width = surface.width;
    const int32_t height = surface.height;
    const auto *handle = OH_NativeWindow_GetBufferHandleFromNative(buffer);
    if (!handle || handle->width != width || handle->height != height ||
        handle->stride < width * 4 || static_cast<int64_t>(handle->stride) * height > handle->size ||
        handle->format != NATIVEBUFFER_PIXEL_FMT_BGRA_8888) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, 0, TAG, "缓冲区不匹配，预期 %{public}d × %{public}d，实际 %{public}d × %{public}d，格式 %{public}d",
            width, height, handle ? handle->width : 0, handle ? handle->height : 0, handle ? handle->format : -1);
        return false;
    }
    OH_NativeBuffer *native = nullptr;
    void *address = nullptr;
    if (OH_NativeBuffer_FromNativeWindowBuffer(buffer, &native) != 0 ||
        OH_NativeBuffer_Map(native, &address) != 0) {
        return false;
    }
    // CPUI 的 0xAARRGGBB 在 ARM64 小端内存里是 BGRA。目标行尾可能有对齐填充。
    auto *base = static_cast<uint8_t *>(address);
    for (int32_t y = 0; y < height; ++y) {
        std::memcpy(base + y * handle->stride, pixels + y * width, width * sizeof(uint32_t));
    }
    return OH_NativeBuffer_Unmap(native) == 0;
}

void Draw()
{
    auto *window = surface.window;
    if (!window || surface.width <= 0 || surface.height <= 0) {
        return;
    }
#ifndef NDEBUG
    const auto start = std::chrono::steady_clock::now();
#endif
    const auto *pixels = winc_draw(surface.width, surface.height, surface.density);
    if (!pixels) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, 0, TAG, "CPUI 离屏绘制失败");
        return;
    }
    OHNativeWindowBuffer *buffer = nullptr;
    int fence = -1;
    int result = OH_NativeWindow_NativeWindowRequestBuffer(window, &buffer, &fence);
    if (result != 0) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, 0, TAG, "申请窗口缓冲区失败 %{public}d", result);
        return;
    }
    // 等待合成器完成上次读取。超时或复制失败时退还缓冲区，不提交无效帧。
    bool ready = true;
    if (fence >= 0) {
        pollfd wait = {fence, POLLIN, 0};
        ready = poll(&wait, 1, 100) > 0 && (wait.revents & POLLIN);
        close(fence);
    }
    if (!ready || !CopyFrame(buffer, pixels)) {
        OH_NativeWindow_NativeWindowAbortBuffer(window, buffer);
        OH_LOG_Print(LOG_APP, LOG_ERROR, 0, TAG, "窗口缓冲区等待超时或复制失败");
        return;
    }
    result = OH_NativeWindow_NativeWindowFlushBuffer(window, buffer, -1, {});
    if (result != 0) {
        OH_NativeWindow_NativeWindowAbortBuffer(window, buffer);
        OH_LOG_Print(LOG_APP, LOG_ERROR, 0, TAG, "提交失败 %{public}d", result);
        return;
    }
#ifndef NDEBUG
    const auto elapsed = std::chrono::steady_clock::now() - start;
    const auto micros = std::chrono::duration_cast<std::chrono::microseconds>(elapsed).count();
    OH_LOG_Print(LOG_APP, LOG_INFO, 0, TAG,
        "CPUI 已提交 %{public}d × %{public}d，缩放 %{public}.2f，耗时 %{public}lld us",
        surface.width, surface.height, surface.density, static_cast<long long>(micros));
#endif
}

void Reset()
{
    if (surface.window) {
        OH_NativeWindow_DestroyNativeWindow(surface.window);
    }
    surface = {};
    winc_release();
}

napi_value Resize(napi_env env, napi_callback_info info)
{
    size_t count = 4;
    napi_value args[4];
    uint64_t id = 0;
    int32_t width = 0;
    int32_t height = 0;
    double density = 0;
    bool lossless = false;
    if (napi_get_cb_info(env, info, &count, args, nullptr, nullptr) != napi_ok || count != 4 ||
        napi_get_value_bigint_uint64(env, args[0], &id, &lossless) != napi_ok || !lossless ||
        napi_get_value_int32(env, args[1], &width) != napi_ok ||
        napi_get_value_int32(env, args[2], &height) != napi_ok ||
        napi_get_value_double(env, args[3], &density) != napi_ok || density <= 0) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, 0, TAG, "窗口参数无效");
        return nullptr;
    }
    if (surface.id != id || !surface.window) {
        Reset();
        const int result = OH_NativeWindow_CreateNativeWindowFromSurfaceId(id, &surface.window);
        if (result != 0) {
            OH_LOG_Print(LOG_APP, LOG_ERROR, 0, TAG, "创建窗口失败 %{public}d", result);
            return nullptr;
        }
        const uint64_t usage = NATIVEBUFFER_USAGE_CPU_READ | NATIVEBUFFER_USAGE_CPU_WRITE | NATIVEBUFFER_USAGE_HW_TEXTURE;
        if (OH_NativeWindow_NativeWindowHandleOpt(surface.window, SET_USAGE, usage) != 0 ||
            OH_NativeWindow_NativeWindowHandleOpt(surface.window, SET_FORMAT, NATIVEBUFFER_PIXEL_FMT_BGRA_8888) != 0) {
            OH_LOG_Print(LOG_APP, LOG_ERROR, 0, TAG, "设置窗口缓冲区格式失败");
            Reset();
            return nullptr;
        }
        surface.id = id;
    }
    surface.width = surface.height = 0;
    if (width <= 0 || height <= 0) {
        return nullptr;
    }
    const int result = OH_NativeWindow_NativeWindowHandleOpt(surface.window, SET_BUFFER_GEOMETRY, width, height);
    if (result != 0) {
        OH_LOG_Print(LOG_APP, LOG_ERROR, 0, TAG, "设置窗口尺寸失败 %{public}d", result);
        return nullptr;
    }
    surface.width = width;
    surface.height = height;
    surface.density = static_cast<float>(density);
    Draw();
    return nullptr;
}

napi_value Detach(napi_env, napi_callback_info)
{
    Reset();
    return nullptr;
}

napi_value Redraw(napi_env, napi_callback_info)
{
    Draw();
    return nullptr;
}

napi_value Dispatch(napi_env env, napi_callback_info info)
{
    size_t count = 1;
    napi_value input = nullptr;
    size_t length = 0;
    if (napi_get_cb_info(env, info, &count, &input, nullptr, nullptr) != napi_ok || count != 1 ||
        napi_get_value_string_utf8(env, input, nullptr, 0, &length) != napi_ok || length > (128U << 20)) {
        napi_throw_type_error(env, nullptr, "编辑请求无效或超过 128 MiB");
        return nullptr;
    }
    std::string bytes(length, '\0');
    if (napi_get_value_string_utf8(env, input, bytes.data(), bytes.size() + 1, &length) != napi_ok) {
        napi_throw_error(env, nullptr, "读取编辑请求失败");
        return nullptr;
    }
    if (winc_dispatch(bytes.data(), length)) {
        Draw();
    }
    // 绘制后再取状态，确保系统输入法收到实际排版后的光标坐标。
    const char *state = winc_state();
    napi_value reply = nullptr;
    if (!state || napi_create_string_utf8(env, state, NAPI_AUTO_LENGTH, &reply) != napi_ok) {
        napi_throw_error(env, nullptr, "读取编辑器状态失败");
        return nullptr;
    }
    return reply;
}

napi_value Init(napi_env env, napi_value exports)
{
    napi_property_descriptor properties[] = {
        {"resize", nullptr, Resize, nullptr, nullptr, nullptr, napi_default, nullptr},
        {"detach", nullptr, Detach, nullptr, nullptr, nullptr, napi_default, nullptr},
        {"dispatch", nullptr, Dispatch, nullptr, nullptr, nullptr, napi_default, nullptr},
        {"redraw", nullptr, Redraw, nullptr, nullptr, nullptr, napi_default, nullptr},
    };
    napi_define_properties(env, exports, sizeof(properties) / sizeof(properties[0]), properties);
    return exports;
}

napi_module module = {1, 0, nullptr, Init, "entry", nullptr, {nullptr}};
} // namespace

extern "C" __attribute__((constructor)) void RegisterEntryModule()
{
    napi_module_register(&module);
}
