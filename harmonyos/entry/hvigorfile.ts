import { HvigorNode, HvigorPlugin } from '@ohos/hvigor';
import { hapTasks, OhosHapContext, OhosPluginId } from '@ohos/hvigor-ohos-plugin';
import { execFileSync } from 'node:child_process';
import { copyFileSync, existsSync, mkdirSync, readdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, join, resolve } from 'node:path';

// PreBuild 校验 executableBinaryPaths，此时模块的 libs 中必须已有可签名的程序。
function buildRust(node: HvigorNode): void {
  const context = node.getContext(OhosPluginId.OHOS_HAP_PLUGIN) as OhosHapContext;
  const root = resolve(node.getNodePath(), '../..');
  const target = 'aarch64-unknown-linux-ohos';
  const sdk = process.env.OHOS_SDK_ROOT ?? join(process.env.DEVECO_SDK_HOME ?? '', 'default', 'openharmony');
  const llvm = join(sdk, 'native', 'llvm', 'bin');
  const env = { ...process.env };
  env.PATH = [join(homedir(), '.cargo', 'bin'), env.PATH].join(delimiter);
  function cargo(args: string[]): void {
    execFileSync('cargo', args, { cwd: root, env, stdio: 'inherit' });
  }

  const compiler = join(llvm, target + '-clang' + (process.platform === 'win32' ? '.cmd' : ''));
  if (!existsSync(compiler)) {
    throw new Error('未找到鸿蒙编译器，请将 OHOS_SDK_ROOT 设为包含 native/llvm 的 OpenHarmony SDK 目录');
  }
  // 默认让 Cargo 检查服务程序的源码和协议是否有更新，另可使用发布清单或指定的离线目录。
  const manifest = env.WINC_REMOTE_SERVERS?.trim();
  if (manifest) {
    if (manifest.split(/\s+/).some(entry => !/^\w+-\w+:[1-9]\d{0,14}:[a-f0-9]{64}$/.test(entry))) {
      throw new Error('WINC_REMOTE_SERVERS 中的系统、文件大小或 SHA-256 无效');
    }
    const channel = env.WINC_UPDATE_CHANNELS?.trim().split(/\s+/)[0] ?? '';
    if (!/^[^=]+=https?:\/\/[^/\s]+/.test(channel)) {
      throw new Error('使用 WINC_REMOTE_SERVERS 时，请用 WINC_UPDATE_CHANNELS 指定下载通道（名称=URL）');
    }
  } else if (env.WINC_SERVER_DIR) {
    env.WINC_SERVER_DIR = resolve(root, env.WINC_SERVER_DIR);
    const entries = readdirSync(env.WINC_SERVER_DIR, { withFileTypes: true });
    if (!entries.some(file => file.isFile() && /^winc-server-\w+-\w+$/.test(file.name))) {
      throw new Error('WINC_SERVER_DIR 中没有可用的 winc-server 程序');
    }
  } else {
    cargo(['run', '--locked', '-p', 'xtask', '--', 'server']);
  }
  env.CARGO_TARGET_AARCH64_UNKNOWN_LINUX_OHOS_LINKER = compiler;
  env.CC_aarch64_unknown_linux_ohos = compiler;
  env.AR_aarch64_unknown_linux_ohos = join(llvm, 'llvm-ar');
  if (context.getBuildMode() === 'debug') {
    env.CARGO_PROFILE_RELEASE_LTO = 'off';
    env.CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '12';
  }
  cargo(['build', '--locked', '--release', '-p', 'winc-ohos', '-p', 'winc-pty',
    '--target', target, '--target-dir', join(root, 'target')]);
  const libs = join(node.getNodePath(), 'libs', 'arm64-v8a');
  mkdirSync(libs, { recursive: true });
  for (const program of ['winc-askpass', 'winc-pty']) {
    copyFileSync(join(root, 'target', target, 'release', program), join(libs, program));
  }
}

const rust: HvigorPlugin = {
  pluginId: 'winc.rust',
  apply(node: HvigorNode): void {
    node.registerTask({
      name: 'buildRust',
      run: () => buildRust(node),
      postDependencies: ['default@PreBuild']
    });
  }
};

export default {
  system: hapTasks,
  plugins: [rust],
};
