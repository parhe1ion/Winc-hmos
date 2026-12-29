#include <mutex>
#include <string>
#include <thread>
#include "hilog/log.h"
#include "napi/native_api.h"

extern "C" void run_probe(void (*report)(const char*));
static std::mutex lock;
static std::string lines;
static std::once_flag started;

static void report(const char* line)
{
    OH_LOG_Print(LOG_APP, LOG_INFO, 0x0, "WincTools", "%{public}s", line);
    std::lock_guard<std::mutex> guard(lock);
    lines += line;
    lines += '\n';
}

static napi_value results(napi_env env, napi_callback_info)
{
    std::call_once(started, [] { std::thread(run_probe, report).detach(); });
    std::lock_guard<std::mutex> guard(lock);
    napi_value text = nullptr;
    napi_create_string_utf8(env, lines.c_str(), lines.size(), &text);
    return text;
}

static napi_value init(napi_env env, napi_value exports)
{
    napi_property_descriptor desc = { "results", nullptr, results, nullptr, nullptr, nullptr, napi_default, nullptr };
    napi_define_properties(env, exports, 1, &desc);
    return exports;
}

static napi_module module = { .nm_version = 1, .nm_register_func = init, .nm_modname = "entry" };
extern "C" __attribute__((constructor)) void RegisterEntryModule(void)
{
    napi_module_register(&module);
}
