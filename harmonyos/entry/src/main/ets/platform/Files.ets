import { common } from '@kit.AbilityKit';
import { BusinessError } from '@kit.BasicServicesKit';
import { fileIo, fileShare, fileUri, picker } from '@kit.CoreFileKit';

export interface FileGrant {
  uri: string;
  path: string;
  persistent: boolean;
}

function policy(uri: string): fileShare.PolicyInfo {
  return { uri, operationMode: fileShare.OperationMode.READ_MODE | fileShare.OperationMode.WRITE_MODE };
}

function localPath(uri: string): string | undefined {
  try {
    const file = new fileUri.FileUri(uri);
    const path = file.path;
    if (file.scheme !== 'file' || file.authority !== 'docs' || file.isRemoteUri() ||
      !path.startsWith('/storage/') || path.includes('\0') || path.split('/').includes('..')) {
      return undefined;
    }
    return path;
  } catch {
    return undefined;
  }
}

export class LocalFileError extends Error {}

async function grant(uris: string[]): Promise<FileGrant | undefined> {
  const uri = uris[0];
  if (!uri) {
    return undefined;
  }
  const path = localPath(uri);
  if (!path) {
    throw new LocalFileError();
  }
  const result: FileGrant = { uri, path, persistent: false };
  try {
    await fileShare.persistPermission([policy(uri)]);
    result.persistent = true;
  } catch {
    // 选择器已经授予本次访问权限，无法持久化时不加入自动恢复列表。
  }
  return result;
}

async function select(context: common.UIAbilityContext, mode: picker.DocumentSelectMode): Promise<FileGrant | undefined> {
  const options = new picker.DocumentSelectOptions();
  options.selectMode = mode;
  options.maxSelectNumber = 1;
  return grant(await new picker.DocumentViewPicker(context).select(options));
}

export function pickFile(context: common.UIAbilityContext): Promise<FileGrant | undefined> {
  return select(context, picker.DocumentSelectMode.FILE);
}

export function pickFolder(context: common.UIAbilityContext): Promise<FileGrant | undefined> {
  return select(context, picker.DocumentSelectMode.FOLDER);
}

export async function pickSaveAs(context: common.UIAbilityContext, name: string): Promise<FileGrant | undefined> {
  const options = new picker.DocumentSaveOptions();
  options.newFileNames = [name];
  // 请求只返回保存位置。部分系统仍会为新路径预建空文件。
  options.autoCreateEmptyFile = false;
  return grant(await new picker.DocumentViewPicker(context).save(options));
}

export async function restoreGrant(uri: string): Promise<FileGrant | undefined> {
  const path = localPath(uri);
  if (!path) {
    return undefined;
  }
  try {
    await fileShare.activatePermission([policy(uri)]);
    if (!await fileIo.access(path, fileIo.AccessModeType.READ)) {
      return undefined;
    }
    return { uri, path, persistent: true };
  } catch {
    return undefined;
  }
}

export async function revokeGrant(uri: string): Promise<void> {
  const policies = [policy(uri)];
  try {
    await fileShare.deactivatePermission(policies);
  } catch {
    // 本次选择后，持久权限可能尚未激活，仍需撤销。
  }
  try {
    await fileShare.revokePermission(policies);
  } catch (error) {
    const failure = error as BusinessError<fileShare.PolicyErrorResult[]>;
    if (failure.data?.[0]?.code !== fileShare.PolicyErrorCode.PERMISSION_NOT_PERSISTED) {
      throw new Error(String(failure.code));
    }
  }
}
