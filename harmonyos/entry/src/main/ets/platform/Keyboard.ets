import { KeyCode as Key } from '@kit.InputKit';
import { ImeEvent } from './Ime';

interface Modifiers {
  command: boolean;
  shift: boolean;
  alt: boolean;
}

function modifiers(event: KeyEvent): Modifiers | undefined {
  if (event.type !== KeyType.Down) {
    return undefined;
  }
  try {
    return {
      command: event.metaKey === 1 || (event.getModifierKeyState?.(['Ctrl']) ?? false),
      shift: event.getModifierKeyState?.(['Shift']) ?? false,
      alt: event.getModifierKeyState?.(['Alt']) ?? false
    };
  } catch {
    return undefined;
  }
}

// 在 onKeyPreIme 中只拦截编辑器快捷键，其他按键交给输入法。
export function shortcut(event: KeyEvent): string {
  const mod = modifiers(event);
  if (!mod) {
    return '';
  }
  const code = event.keyCode;
  if (mod.alt) {
    return !mod.command && mod.shift && code === Key.KEYCODE_F ? 'format' : '';
  }
  if (!mod.command) {
    return '';
  }
  switch (code) {
    case Key.KEYCODE_O: return mod.shift ? 'folder' : 'open';
    case Key.KEYCODE_S: return mod.shift ? 'saveAs' : 'save';
    case Key.KEYCODE_Z: return mod.shift ? 'redo' : 'undo';
    case Key.KEYCODE_F: return mod.shift ? 'search' : 'find';
    case Key.KEYCODE_TAB: return mod.shift ? 'previous' : 'next';
    case Key.KEYCODE_EQUALS:
    case Key.KEYCODE_PLUS:
    case Key.KEYCODE_NUMPAD_ADD: return 'zoomIn';
  }
  if (mod.shift) {
    return '';
  }
  switch (code) {
    case Key.KEYCODE_N: return 'new';
    case Key.KEYCODE_Y: return 'redo';
    case Key.KEYCODE_A: return 'all';
    case Key.KEYCODE_X: return 'cut';
    case Key.KEYCODE_C: return 'copy';
    case Key.KEYCODE_V: return 'paste';
    case Key.KEYCODE_W: return 'close';
    case Key.KEYCODE_P: return 'quick';
    case Key.KEYCODE_B: return 'sidebar';
    case Key.KEYCODE_SLASH: return 'comment';
    case Key.KEYCODE_D: return 'duplicate';
    case Key.KEYCODE_MINUS:
    case Key.KEYCODE_NUMPAD_SUBTRACT: return 'zoomOut';
    case Key.KEYCODE_0:
    case Key.KEYCODE_NUMPAD_0: return 'zoomReset';
    default: return '';
  }
}

function movement(code: number, numLock?: boolean): string {
  switch (code) {
    case Key.KEYCODE_DPAD_UP: return 'up';
    case Key.KEYCODE_DPAD_DOWN: return 'down';
    case Key.KEYCODE_DPAD_LEFT: return 'left';
    case Key.KEYCODE_DPAD_RIGHT: return 'right';
    case Key.KEYCODE_MOVE_HOME: return 'home';
    case Key.KEYCODE_MOVE_END: return 'end';
    case Key.KEYCODE_PAGE_UP: return 'pageUp';
    case Key.KEYCODE_PAGE_DOWN: return 'pageDown';
    case Key.KEYCODE_DEL: return 'backspace';
    case Key.KEYCODE_FORWARD_DEL: return 'delete';
  }
  if (numLock === false) {
    switch (code) {
      case Key.KEYCODE_NUMPAD_1: return 'end';
      case Key.KEYCODE_NUMPAD_2: return 'down';
      case Key.KEYCODE_NUMPAD_3: return 'pageDown';
      case Key.KEYCODE_NUMPAD_4: return 'left';
      case Key.KEYCODE_NUMPAD_6: return 'right';
      case Key.KEYCODE_NUMPAD_7: return 'home';
      case Key.KEYCODE_NUMPAD_8: return 'up';
      case Key.KEYCODE_NUMPAD_9: return 'pageUp';
      case Key.KEYCODE_NUMPAD_DOT: return 'delete';
    }
  }
  return '';
}

function printable(event: KeyEvent, shift: boolean): string {
  const code = event.keyCode;
  if (event.isNumLockOn === false && code >= Key.KEYCODE_NUMPAD_0 && code <= Key.KEYCODE_NUMPAD_9) {
    return '';
  }
  const point = event.unicode ?? 0;
  if (point >= 0x20 && point <= 0x10FFFF && !(point >= 0x7F && point < 0xA0) &&
    !(point >= 0xD800 && point <= 0xDFFF)) {
    return String.fromCodePoint(point);
  }
  const text = event.keyText;
  if (text.length === 1 && text.charCodeAt(0) >= 0xA0) {
    return text;
  }
  // 部分物理键盘只上报键码。没有布局字符时，按标准英文键位补足。
  if (code >= Key.KEYCODE_A && code <= Key.KEYCODE_Z) {
    const upper = shift !== (event.isCapsLockOn ?? false);
    return String.fromCharCode((upper ? 65 : 97) + code - Key.KEYCODE_A);
  }
  if (code >= Key.KEYCODE_0 && code <= Key.KEYCODE_9) {
    return (shift ? ')!@#$%^&*(' : '0123456789').charAt(code - Key.KEYCODE_0);
  }
  if (code >= Key.KEYCODE_NUMPAD_0 && code <= Key.KEYCODE_NUMPAD_9) {
    return String(code - Key.KEYCODE_NUMPAD_0);
  }
  switch (code) {
    case Key.KEYCODE_SPACE: return ' ';
    case Key.KEYCODE_COMMA: return shift ? '<' : ',';
    case Key.KEYCODE_PERIOD: return shift ? '>' : '.';
    case Key.KEYCODE_GRAVE: return shift ? '~' : '`';
    case Key.KEYCODE_MINUS: return shift ? '_' : '-';
    case Key.KEYCODE_EQUALS: return shift ? '+' : '=';
    case Key.KEYCODE_LEFT_BRACKET: return shift ? '{' : '[';
    case Key.KEYCODE_RIGHT_BRACKET: return shift ? '}' : ']';
    case Key.KEYCODE_BACKSLASH: return shift ? '|' : '\\';
    case Key.KEYCODE_SEMICOLON: return shift ? ':' : ';';
    case Key.KEYCODE_APOSTROPHE: return shift ? '"' : '\'';
    case Key.KEYCODE_SLASH: return shift ? '?' : '/';
    case Key.KEYCODE_STAR:
    case Key.KEYCODE_NUMPAD_MULTIPLY: return '*';
    case Key.KEYCODE_POUND: return '#';
    case Key.KEYCODE_AT: return '@';
    case Key.KEYCODE_PLUS:
    case Key.KEYCODE_NUMPAD_ADD: return '+';
    case Key.KEYCODE_NUMPAD_SUBTRACT: return '-';
    case Key.KEYCODE_NUMPAD_DIVIDE: return '/';
    case Key.KEYCODE_NUMPAD_DOT: return '.';
    case Key.KEYCODE_NUMPAD_COMMA: return ',';
    case Key.KEYCODE_NUMPAD_EQUALS: return '=';
    case Key.KEYCODE_NUMPAD_LEFT_PAREN: return '(';
    case Key.KEYCODE_NUMPAD_RIGHT_PAREN: return ')';
    default: return text.length === 1 && text >= ' ' && text <= '~' ? text : '';
  }
}

// 仅从编辑区的 onKeyEvent 调用，此时输入法已放行该按键。
export function fallbackKey(event: KeyEvent): ImeEvent | undefined {
  const mod = modifiers(event);
  if (!mod || mod.alt) {
    return undefined;
  }
  const code = event.keyCode;
  const name = movement(code, event.isNumLockOn);
  if (name) {
    return { op: 'edit', name, word: mod.command, extend: mod.shift };
  }
  if (mod.command) {
    return undefined;
  }
  switch (code) {
    case Key.KEYCODE_ESCAPE: return { op: 'cancel' };
    case Key.KEYCODE_TAB: return { op: 'edit', name: 'tab', extend: mod.shift };
    case Key.KEYCODE_ENTER:
    case Key.KEYCODE_NUMPAD_ENTER:
    case Key.KEYCODE_LINEFEED: return { op: 'edit', name: 'newline' };
  }
  const text = printable(event, mod.shift);
  if (text) {
    return { op: 'input', text };
  }
  return undefined;
}
