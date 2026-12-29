#!/usr/bin/env bash
# 在仓库外构建调试探针，不修改 Winc 的工作区依赖、签名或配置。
set -euo pipefail
mode=${1:-host}
case "$mode" in
    host|build) ;;
    *) echo '用法：bash harmonyos/probes/run.sh [host|build]' >&2; exit 2 ;;
esac
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
export PATH="$HOME/.cargo/bin:$PATH"
work=$(mktemp -d /tmp/winc-tools-XXXXXX)
echo "临时工程 $work"
if [[ "$mode" == host ]]; then
    trap 'rm -rf -- "$work"' EXIT
fi
cd "$work"
export CARGO_TARGET_DIR="$work/target"
mkdir src
cp "$here"/src/*.rs src/
cp "$root/rust-toolchain.toml" .
cat > Cargo.toml <<TOML
[workspace]
[package]
name="winc-probe"
version="0.1.0"
edition="2024"
publish=false

[lib]
crate-type=["rlib","staticlib"]

[[bin]]
name="helper"
path="src/helper.rs"

[[bin]]
name="host"
path="src/host.rs"

[[bin]]
name="winc-pty"
path="$root/crates/winc-pty/src/main.rs"

[dependencies]
winc-pty={path="$root/crates/winc-pty"}
winc-version={path="$root/crates/winc-version"}
anyhow="1"
rand="0.10"
winc-backend={path="$root/crates/winc-backend"}
winc-core={path="$root/crates/winc-core"}
winc-editor={path="$root/crates/winc-editor"}
winc-syntax={path="$root/crates/winc-syntax"}
winc-lsp={path="$root/crates/winc-lsp"}
gix={version="=0.91.0",default-features=false,features=["basic","sha1","status"]}
russh={version="=0.67.1",default-features=false,features=["ring"]}
tokio-util={version="0.7",features=["io-util"]}
tokio={version="1",features=["rt","io-util","time","macros","net","sync"]}
serde_json="1"
libc="0.2"
ropey={version="1.6",default-features=false,features=["simd","cr_lines"]}

[profile.dev]
debug=0
TOML

# 只打包本次创建的 Git 对象、索引和测试文件。禁用主机的模板、钩子和用户配置。
(
    mkdir fixture
    cd fixture
    fixture_git() {
        env -i PATH="$PATH" HOME="$PWD" GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null \
            git -c user.name=Winc -c user.email=probe@example.invalid "$@"
    }
    fixture_git init -q --template= --initial-branch=main --object-format=sha1
    printf '标题\n旧内容\n尾行\n' > tracked.txt
    fixture_git add tracked.txt
    fixture_git commit -qm fixture
    printf '标题\n修改后的内容\n尾行\n' > tracked.txt
    printf '新增\n' > new.txt
    test "$(fixture_git status --porcelain)" = $' M tracked.txt\n?? new.txt'
    {
        echo '&['
        for item in .git/{HEAD,config,index,refs/heads/main,objects/??/*} tracked.txt new.txt; do
            printf '("%s",include_bytes!("../fixture/%s") as &[u8]),\n' "$item" "$item"
        done
        echo ']'
    } > ../src/fixture.rs
)

cargo build -j 4
target/debug/host
if [[ "$mode" == host ]]; then
    exit 0
fi

sdk=${OHOS_SDK_ROOT:-/Applications/DevEco-Studio.app/Contents/sdk/default/openharmony}
target=aarch64-unknown-linux-ohos
export CC_aarch64_unknown_linux_ohos="$sdk/native/llvm/bin/$target-clang"
export AR_aarch64_unknown_linux_ohos="$sdk/native/llvm/bin/llvm-ar"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_LINKER="$CC_aarch64_unknown_linux_ohos"
cargo build --locked -j 4 --target "$target" --lib --bin helper --bin winc-pty

devecocli create --template native-cpp --app-name WincTools --bundle-name dev.winc.probes \
    --project-path "$work/hap" --api-level 26 --device-types 2in1
out=$work/target/$target/debug
cd hap/entry
mkdir -p libs/arm64-v8a
cp "$out/helper" "$out/winc-pty" libs/arm64-v8a/
cp "$here/Index.ets" src/main/ets/pages/
cp "$here/napi.cpp" src/main/cpp/napi_init.cpp
echo 'export const results: () => string;' > src/main/cpp/types/libentry/Index.d.ts
cat > src/main/cpp/CMakeLists.txt <<CMAKE
cmake_minimum_required(VERSION 3.16)
project(WincTools)
add_library(entry SHARED napi_init.cpp)
target_compile_features(entry PRIVATE cxx_std_17)
target_link_options(entry PRIVATE "-Wl,--exclude-libs,ALL" "-Wl,--gc-sections" "-Wl,-s")
target_link_libraries(entry PRIVATE "$out/libwinc_probe.a" libace_napi.z.so libhilog_ndk.z.so)
CMAKE
python3 - <<'PY'
import json, re
from pathlib import Path
def read(path):
    return json.loads(re.sub(r',\s*([}\]])',r'\1',path.read_text()))
manifest=Path('src/main/module.json5')
app=read(manifest)
module=app['module']
module.pop('extensionAbilities',None)
module['extractNativeLibs']=True
module['executableBinaryPaths']=[dict(path='libs/arm64-v8a/'+name) for name in ['helper','winc-pty']]
module['requestPermissions']=[]
labels=Path('src/main/resources/base/element/string.json')
strings=read(labels)
for item in strings['string']:
    if item['name']=='EntryAbility_label':
        item['value']='WincTools'
labels.write_text(json.dumps(strings,indent=2))
manifest.write_text(json.dumps(app,indent=2))
config=Path('build-profile.json5')
build=read(config)
build['buildOption']['externalNativeOptions']['abiFilters']=['arm64-v8a']
build['buildOptionSet']=[dict(name='debug',nativeLib=dict(collectAllLibs=True,debugSymbol=dict(strip=False,exclude=[])))]
config.write_text(json.dumps(build,indent=2))
PY
cd ..
devecocli check arkts
devecocli build
echo "测试工程 $work/hap"
