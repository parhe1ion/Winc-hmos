import { BusinessError } from '@kit.BasicServicesKit';
import { inputMethod } from '@kit.IMEKit';
import { hilog } from '@kit.PerformanceAnalysisKit';

export interface ImeEvent {
  op: string;
  text?: string;
  start?: number;
  end?: number;
  length?: number;
  left?: boolean;
  name?: string;
  extend?: boolean;
  word?: boolean;
}

interface EditorContext {
  text: string;
  start: number;
  end: number;
  cursor: inputMethod.CursorInfo;
}

function direction(key: inputMethod.Direction): string {
  switch (key) {
    case inputMethod.Direction.CURSOR_LEFT: return 'left';
    case inputMethod.Direction.CURSOR_RIGHT: return 'right';
    case inputMethod.Direction.CURSOR_UP: return 'up';
    case inputMethod.Direction.CURSOR_DOWN: return 'down';
  }
  return '';
}

// 输入法按 UTF-16 单元查询上下文，截取时避开代理对中间。
function nearby(text: string, from: number, to: number): string {
  if (from > 0 && (text.charCodeAt(from) & 0xFC00) === 0xDC00) {
    from++;
  }
  if (to < text.length && (text.charCodeAt(to) & 0xFC00) === 0xDC00) {
    to--;
  }
  return text.slice(from, to);
}

export class EditorIme {
  private controller: inputMethod.InputMethodController = inputMethod.getController();
  private send: (event: ImeEvent) => void;
  private action: (name: string) => void;
  private focused: boolean = false;
  private attached: boolean = false;
  private composing: boolean = false;
  private session: number = 0;
  private transition: Promise<void> = Promise.resolve();
  private unsubscribe: Array<() => void> = [];
  private current: EditorContext = {
    text: '', start: 0, end: 0, cursor: { left: 0, top: 0, height: 1, width: 1 }
  };
  private reported?: EditorContext;
  private reporting: boolean = false;

  constructor(send: (event: ImeEvent) => void, action: (name: string) => void) {
    this.send = send;
    this.action = action;
  }

  isAttached(): boolean {
    return this.attached;
  }

  focus(): void {
    if (this.focused) {
      return;
    }
    this.focused = true;
    const session = ++this.session;
    this.transition = this.transition.then(() => this.attach(session));
  }

  blur(): void {
    if (!this.focused) {
      return;
    }
    this.focused = false;
    this.session++;
    // TextInput 会自行接管输入法。立即停用旧回调，只移除本次绑定的监听。
    for (const off of this.unsubscribe) {
      try {
        off();
      } catch (error) {
        hilog.warn(0, 'WincIME', '取消监听失败 %{public}d', (error as BusinessError).code);
      }
    }
    this.unsubscribe = [];
    if (this.attached) {
      this.attached = false;
      this.transition = this.detach();
    }
    if (this.composing) {
      this.composing = false;
      this.send({ op: 'cancel' });
    }
  }

  private async attach(session: number): Promise<void> {
    if (this.session !== session) {
      return;
    }
    const controller = this.controller;
    try {
      // 必须在绑定前同时注册两个预编辑回调。
      const preview = (text: string, range: inputMethod.Range): void => {
        this.emit(session, { op: 'preview', text, start: range.start, end: range.end });
      };
      const finish = (): void => this.emit(session, { op: 'finish' });
      controller.on('setPreviewText', preview);
      this.unsubscribe.push(() => controller.off('setPreviewText', preview));
      controller.on('finishTextPreview', finish);
      this.unsubscribe.push(() => controller.off('finishTextPreview', finish));
      const state = this.current;
      await controller.attach(true, {
        inputAttribute: {
          textInputType: inputMethod.TextInputType.MULTILINE,
          enterKeyType: inputMethod.EnterKeyType.NEWLINE
        },
        newEditBox: true,
        selection: { start: Math.min(state.start, state.end), end: Math.max(state.start, state.end) },
        cursorInfo: state.cursor
      });
      if (session !== this.session) {
        await this.detach();
        return;
      }
      this.attached = true;
      this.listen(session);
      this.reported = undefined;
      this.report();
    } catch (error) {
      if (session === this.session) {
        this.attachmentFailed(error as BusinessError);
      }
    }
  }

  private attachmentFailed(error: BusinessError): void {
    this.blur();
    hilog.warn(0, 'WincIME', '绑定输入法失败 %{public}d', error.code);
  }

  private async detach(): Promise<void> {
    try {
      await this.controller.detach();
    } catch (error) {
      const code = (error as BusinessError).code;
      if (code !== 12800009) {
        hilog.warn(0, 'WincIME', '解绑输入法失败 %{public}d', code);
      }
    }
  }

  private emit(session: number, event: ImeEvent): void {
    if (session === this.session) {
      this.composing = event.op === 'preview';
      this.send(event);
    }
  }

  private listen(session: number): void {
    const c = this.controller;
    const insert = (text: string): void => this.emit(session, { op: 'input', text });
    const left = (length: number): void => this.emit(session, { op: 'delete', left: true, length });
    const right = (length: number): void => this.emit(session, { op: 'delete', left: false, length });
    const enter = (): void => this.emit(session, { op: 'edit', name: 'newline' });
    const move = (key: inputMethod.Direction): void => this.emit(session, { op: 'edit', name: direction(key) });
    const extend = (key: inputMethod.Movement): void =>
      this.emit(session, { op: 'edit', name: direction(key.direction), extend: true });
    const select = (range: inputMethod.Range): void => {
      if (range.start >= 0 && range.end >= 0) {
        this.emit(session, { op: 'select', start: range.start, end: range.end });
      }
    };
    const command = (key: inputMethod.ExtendAction): void => {
      if (session !== this.session) {
        return;
      }
      switch (key) {
        case inputMethod.ExtendAction.SELECT_ALL: this.emit(session, { op: 'edit', name: 'all' }); break;
        case inputMethod.ExtendAction.COPY: this.action('copy'); break;
        case inputMethod.ExtendAction.CUT: this.action('cut'); break;
        case inputMethod.ExtendAction.PASTE: this.action('paste'); break;
      }
    };
    const before = (length: number): string => {
      const state = this.current;
      const at = Math.min(state.start, state.end);
      return session === this.session ? nearby(state.text, Math.max(0, at - length), at) : '';
    };
    const after = (length: number): string => {
      const state = this.current;
      const at = Math.max(state.start, state.end);
      return session === this.session ? nearby(state.text, at, at + length) : '';
    };
    const index = (): number => session === this.session ? this.current.end : 0;
    try {
      c.on('insertText', insert);
      this.unsubscribe.push(() => c.off('insertText', insert));
      c.on('deleteLeft', left);
      this.unsubscribe.push(() => c.off('deleteLeft', left));
      c.on('deleteRight', right);
      this.unsubscribe.push(() => c.off('deleteRight', right));
      c.on('sendFunctionKey', enter);
      this.unsubscribe.push(() => c.off('sendFunctionKey', enter));
      c.on('moveCursor', move);
      this.unsubscribe.push(() => c.off('moveCursor', move));
      c.on('selectByMovement', extend);
      this.unsubscribe.push(() => c.off('selectByMovement', extend));
      c.on('selectByRange', select);
      this.unsubscribe.push(() => c.off('selectByRange', select));
      c.on('handleExtendAction', command);
      this.unsubscribe.push(() => c.off('handleExtendAction', command));
      c.on('getLeftTextOfCursor', before);
      this.unsubscribe.push(() => c.off('getLeftTextOfCursor', before));
      c.on('getRightTextOfCursor', after);
      this.unsubscribe.push(() => c.off('getRightTextOfCursor', after));
      c.on('getTextIndexAtCursor', index);
      this.unsubscribe.push(() => c.off('getTextIndexAtCursor', index));
    } catch (error) {
      this.attachmentFailed(error as BusinessError);
    }
  }

  sync(text: string, start: number, end: number, left: number, top: number, height: number): void {
    this.current = {
      text, start, end,
      cursor: {
        left: Math.max(0, Math.round(left)), top: Math.max(0, Math.round(top)),
        height: Math.max(1, Math.round(height)), width: 1
      }
    };
    this.report();
  }

  // 滚动只更新坐标。异步调用期间若有多次更新，下一次直接发送最新值。
  private async report(): Promise<void> {
    if (!this.attached || this.reporting) {
      return;
    }
    this.reporting = true;
    while (this.attached && this.reported !== this.current) {
      const session = this.session;
      const prior = this.reported;
      const next = this.current;
      this.reported = next;
      try {
        if (!prior || prior.text !== next.text || prior.start !== next.start || prior.end !== next.end) {
          await this.controller.changeSelection(next.text, Math.min(next.start, next.end), Math.max(next.start, next.end));
        }
        if (session === this.session && (!prior || prior.cursor.left !== next.cursor.left ||
          prior.cursor.top !== next.cursor.top || prior.cursor.height !== next.cursor.height)) {
          await this.controller.updateCursor(next.cursor);
        }
      } catch (error) {
        if (session === this.session) {
          const code = (error as BusinessError).code;
          if (code === 12800009) {
            this.attached = false;
            this.blur();
          } else {
            hilog.warn(0, 'WincIME', '同步输入法失败 %{public}d', code);
          }
        }
      }
    }
    this.reporting = false;
  }
}
