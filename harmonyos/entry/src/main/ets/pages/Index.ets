import { abilityAccessCtrl, common, ConfigurationConstant } from '@kit.AbilityKit';
import { window } from '@kit.ArkUI';
import { pasteboard } from '@kit.BasicServicesKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { FileGrant, LocalFileError, pickFile, pickFolder, pickSaveAs, restoreGrant, revokeGrant } from '../platform/Files';
import { EditorIme, ImeEvent } from '../platform/Ime';
import { translateKey } from '../platform/Keyboard';
import { ClipboardRequest, dispatch, EditorEvent, EditorState, FilePanel, ImeContext, SurfaceController } from '../platform/Bridge';

@Entry
@Component
struct Index {
  private host: common.UIAbilityContext = this.getUIContext().getHostContext() as common.UIAbilityContext;
  private win?: window.Window;
  private controller: SurfaceController = new SurfaceController(this.getUIContext(), () => this.syncLayout());
  private ime: EditorIme = new EditorIme((event: ImeEvent) => this.send(event as EditorEvent),
    (name: string) => this.send({ op: 'edit', name }));
  private current?: ImeContext;
  private left: number = 0;
  private top: number = 0;
  private active: boolean = true;
  private visiblePage: boolean = true;
  private ready: boolean = false;
  private picking: boolean = false;
  private quitting: boolean = false;
  private polling: number = -1;
  private writing: number = -1;
  private moving: number = -1;
  private rememberWindow?: boolean;
  private dirtySince: number = 0;
  private firstScroll: boolean = true;
  @State private launchError: ResourceStr = '';

  private dark(): boolean {
    return this.host.config.colorMode === ConfigurationConstant.ColorMode.COLOR_MODE_DARK;
  }

  private message(message: ResourceStr): void {
    hilog.warn(0, 'WincCPUI', '%{private}s', message);
    try {
      this.getUIContext().getPromptAction().showToast({ message });
    } catch {
      hilog.warn(0, 'WincCPUI', '当前窗口无法显示通知');
    }
  }

  private syncIme(): void {
    const state = this.current;
    if (!this.ready || !this.visiblePage || !this.active || this.picking || !state?.allowed) {
      this.ime.blur();
      return;
    }
    const ui = this.getUIContext();
    let rect: window.Rect | undefined = undefined;
    try {
      rect = this.win?.getWindowProperties().windowRect;
    } catch {
      this.ime.blur();
      return;
    }
    this.ime.sync(state.text, state.start, state.end,
      (rect?.left ?? 0) + ui.vp2px(this.left + state.x),
      (rect?.top ?? 0) + ui.vp2px(this.top + state.y),
      ui.vp2px(state.height));
    this.ime.focus();
  }

  private syncLayout(): void {
    if (this.ready) {
      this.send({ op: 'state' });
    }
  }

  // 窗口移动不会重建绘图表面。把同一帧的窗口与组件位置变化合并后再读取屏幕坐标。
  private moved = (): void => {
    if (this.ready && this.visiblePage && this.active && this.moving === -1) {
      this.moving = setTimeout(() => {
        this.moving = -1;
        this.syncIme();
      }, 16);
    }
  };

  private focus(): void {
    if (this.visiblePage && this.ready && !this.picking) {
      try {
        this.getUIContext().getFocusController().requestFocus('workspace');
      } catch {
        return;
      }
      this.syncIme();
    }
  }

  private flush(wait: boolean): boolean {
    clearTimeout(this.writing);
    this.dirtySince = 0;
    if (!this.ready) {
      return true;
    }
    return !this.send({ op: 'checkpoint', wait }).error;
  }

  private schedule(): void {
    if (this.dirtySince === 0) {
      this.dirtySince = Date.now();
    }
    clearTimeout(this.writing);
    const wait = Math.min(450, Math.max(0, 4000 - (Date.now() - this.dirtySince)));
    this.writing = setTimeout(() => this.flush(false), wait);
  }

  private async syncWindowPlacement(enabled: boolean): Promise<void> {
    this.rememberWindow = enabled;
    try {
      await this.host.windowStage.setWindowRectAutoSave(enabled);
    } catch {
      hilog.warn(0, 'WincCPUI', '系统无法设置窗口位置记忆');
    }
  }

  private send(event: EditorEvent): EditorState {
    const state = dispatch(event);
    if (state.restore_window !== this.rememberWindow) {
      this.syncWindowPlacement(state.restore_window);
    }
    if (state.loaded_ms !== null) {
      hilog.info(0, 'WincCPUI', '工作区后台打开耗时 %{public}d ms', state.loaded_ms);
    }
    if (state.error) {
      this.message(state.error);
    }
    if (state.panel) {
      this.pick(state.panel);
    }
    if (state.clipboard) {
      this.clipboard(state.clipboard);
    }
    if (state.ime) {
      this.current = state.ime;
      this.syncIme();
    }
    if (state.changed && this.ready) {
      this.schedule();
    }
    if (state.quit && event.op !== 'checkpoint' && !this.quitting && this.flush(true)) {
      this.quitting = true;
      setTimeout(() => this.host.terminateSelf(), 0);
    }
    clearTimeout(this.polling);
    if (this.visiblePage && this.ready && !this.quitting) {
      this.polling = setTimeout(() => this.send({ op: 'poll' }), state.delay);
    }
    return state;
  }

  private async start(): Promise<void> {
    this.launchError = '';
    try {
      const state = dispatch({ op: 'boot', folder: this.host.filesDir,
        native_libs: this.host.applicationInfo.nativeLibraryPath,
        language: this.host.config.language, dark: this.dark() });
      if (state.error) {
        this.launchError = state.error;
        return;
      }
      this.syncWindowPlacement(state.restore_window);
      if (state.restore) {
        const grants: FileGrant[] = [];
        for (const uri of state.uris) {
          const grant = await restoreGrant(uri);
          if (grant) {
            grants.push(grant);
          }
        }
        this.send({ op: 'restore', grants });
      }
      await this.revoke(state.revoke);
      this.ready = true;
      this.send({ op: 'state' });
      setTimeout(() => this.focus(), 45);
    } catch (error) {
      this.launchError = $r('app.string.initial_error', (error as Error).message);
    }
  }

  private closing = async (): Promise<boolean> => {
    if (!this.ready || this.quitting) {
      return false;
    }
    this.send({ op: 'quit' });
    return true;
  };

  private stageChanged = (event: window.WindowStageEventType): void => {
    if (!this.ready) {
      return;
    }
    if (event === window.WindowStageEventType.ACTIVE) {
      this.active = true;
      this.send({ op: 'focus', active: true });
      this.send({ op: 'theme', dark: this.dark() });
      this.focus();
    } else if (event === window.WindowStageEventType.INACTIVE) {
      this.active = false;
      this.ime.blur();
      this.send({ op: 'focus', active: false });
      this.flush(true);
    }
  };

  aboutToAppear(): void {
    try {
      this.win = this.host.windowStage.getMainWindowSync();
      this.win.on('windowWillClose', this.closing);
      this.host.windowStage.on('windowStageEvent', this.stageChanged);
      this.win.on('windowRectChange', this.moved);
    } catch {
      this.message($r('app.string.stage_error'));
    }
    this.start();
  }

  aboutToDisappear(): void {
    this.visiblePage = false;
    try {
      this.host.windowStage.off('windowStageEvent', this.stageChanged);
      this.win?.off('windowWillClose', this.closing);
      this.win?.off('windowRectChange', this.moved);
    } catch {
      hilog.warn(0, 'WincCPUI', '窗口已关闭，无法移除监听');
    }
    this.ime.blur();
    this.flush(true);
    clearTimeout(this.polling);
    clearTimeout(this.moving);
    this.moving = -1;
    this.ready = false;
    this.win = undefined;
  }

  onPageShow(): void {
    this.visiblePage = true;
    if (this.ready) {
      this.controller.redraw();
      this.syncLayout();
      this.focus();
    }
  }

  onPageHide(): void {
    this.visiblePage = false;
    this.ime.blur();
    clearTimeout(this.polling);
    this.flush(true);
  }

  onBackPress(): boolean {
    if (!this.ready) {
      return false;
    }
    this.send({ op: 'edit', name: 'escape' });
    return true;
  }

  private async pick(panel: FilePanel): Promise<void> {
    this.picking = true;
    this.ime.blur();
    let grant: FileGrant | undefined = undefined;
    try {
      if (panel.kind === 'folder') {
        grant = await pickFolder(this.host);
      } else if (panel.kind === 'save') {
        grant = await pickSaveAs(this.host, panel.name);
      } else {
        grant = await pickFile(this.host);
      }
      if (grant && !grant.persistent) {
        this.message($r('app.string.temporary_grant'));
      }
    } catch (error) {
      this.message(error instanceof LocalFileError ? $r('app.string.local_files') :
        $r('app.string.picker_error', (error as Error).message));
    } finally {
      this.picking = false;
      this.send({ op: 'picked', grant });
      this.focus();
    }
  }

  private async revoke(uris: string[]): Promise<void> {
    const done: string[] = [];
    for (const uri of uris) {
      try {
        await revokeGrant(uri);
        done.push(uri);
      } catch (error) {
        this.message($r('app.string.revoke_error', (error as Error).message));
      }
    }
    if (done.length > 0) {
      this.send({ op: 'revoked', uris: done });
    }
  }

  private async forget(): Promise<void> {
    this.picking = true;
    try {
      await this.revoke(this.send({ op: 'forget' }).revoke);
    } finally {
      this.picking = false;
    }
    this.focus();
  }

  private async clipboard(request: ClipboardRequest): Promise<void> {
    const board = pasteboard.getSystemPasteboard();
    let text: string | undefined = undefined;
    let success = false;
    try {
      if (request.text === null) {
        if (board.hasDataType(pasteboard.MIMETYPE_TEXT_PLAIN)) {
          const permissions = await abilityAccessCtrl.createAtManager().requestPermissionsFromUser(
            this.host, ['ohos.permission.READ_PASTEBOARD']);
          if (permissions.authResults[0] !== 0) {
            this.message($r('app.string.clipboard_denied'));
            this.send({ op: 'clipboard', id: request.id, success: false });
            return;
          }
          text = (await board.getData()).getPrimaryText();
        }
      } else {
        await board.setData(pasteboard.createData(pasteboard.MIMETYPE_TEXT_PLAIN, request.text));
      }
      success = true;
    } catch (error) {
      this.message($r('app.string.clipboard_error', (error as Error).message));
    }
    this.send({ op: 'clipboard', id: request.id, success, text });
  }

  private handleKey(event: KeyEvent, beforeIme: boolean): boolean {
    if (!this.ready || this.picking) {
      return false;
    }
    const edit = translateKey(event, beforeIme, this.current?.allowed ?? false);
    if (!edit) {
      return false;
    }
    if (edit.pressed && edit.ctrl && edit.shift && edit.alt && edit.name === 'backspace') {
      this.getUIContext().showAlertDialog({
        title: $r('app.string.forget_title'),
        message: $r('app.string.forget_message'),
        primaryButton: { value: $r('app.string.cancel'), action: () => this.focus() },
        secondaryButton: { value: $r('app.string.revoke'), action: () => this.forget() }
      });
      return true;
    }
    this.send(edit);
    return true;
  }

  private mouse(event: MouseEvent): void {
    if (!this.ready || this.picking) {
      return;
    }
    const kind = event.action === MouseAction.Press ? 'down' : event.action === MouseAction.Move ? 'move' : 'up';
    const button = event.button === MouseButton.Right ? 'right' : event.button === MouseButton.Middle ? 'middle' : 'left';
    this.send({ op: 'pointer', kind, x: event.x, y: event.y, button,
      shift: event.getModifierKeyState?.(['Shift']), ctrl: event.getModifierKeyState?.(['Ctrl']) });
  }

  private touch(event: TouchEvent): void {
    if (!this.ready || this.picking || event.source === SourceType.Mouse) {
      return;
    }
    const point = event.changedTouches[0] ?? event.touches[0];
    if (point) {
      const kind = event.type === TouchType.Down ? 'down' : event.type === TouchType.Move ? 'move' : 'up';
      this.send({ op: 'pointer', kind, x: point.x, y: point.y });
    }
  }

  private axis(event: AxisEvent): void {
    if (!this.ready || this.picking || event.action !== AxisAction.UPDATE) {
      this.firstScroll = true;
      return;
    }
    const dx = event.getHorizontalAxisValue();
    const dy = event.getVerticalAxisValue();
    if (dx === 0 && dy === 0) {
      return;
    }
    this.send({ op: 'scroll', x: event.x, y: event.y, dx, dy, first: this.firstScroll,
      shift: event.getModifierKeyState?.(['Shift']), ctrl: event.getModifierKeyState?.(['Ctrl']) });
    this.firstScroll = false;
  }

  build() {
    Stack() {
      XComponent({ type: XComponentType.SURFACE, controller: this.controller })
        .id('workspace').width('100%').height('100%').focusable(true).defaultFocus(true).focusOnTouch(true)
        .onAreaChange((_old: Area, area: Area) => {
          this.left = Number(area.globalPosition.x);
          this.top = Number(area.globalPosition.y);
          this.moved();
        })
        .onMouse((event: MouseEvent) => this.mouse(event))
        .onHover((inside: boolean) => {
          if (!inside && this.ready) {
            this.send({ op: 'leave' });
          }
        })
        .onTouch((event: TouchEvent) => this.touch(event))
        .onAxisEvent((event: AxisEvent) => this.axis(event))
        .onKeyPreIme((event: KeyEvent) => this.handleKey(event, true))
        .onKeyEvent((event: KeyEvent) => this.handleKey(event, false))
      if (this.launchError !== '') {
        Column({ space: 16 }) {
          Text(this.launchError)
          Button($r('app.string.retry')).onClick(() => this.start())
        }.padding(24)
      }
    }.width('100%').height('100%')
  }
}
