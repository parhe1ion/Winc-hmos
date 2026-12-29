import { KeyCode as Key } from '@kit.InputKit';
import { EditorEvent } from './Bridge';

interface Modifiers {
  command: boolean;
  shift: boolean;
  alt: boolean;
}

function modifiers(event: KeyEvent): Modifiers | undefined {
  if (event.type !== KeyType.Down && event.type !== KeyType.Up) {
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

function keyName(event: KeyEvent): string {
  const key = event.keyCode;
  const moving = movement(key, event.isNumLockOn);
  if (moving) {
    return moving;
  }
  if (key >= Key.KEYCODE_A && key <= Key.KEYCODE_Z) {
    return String.fromCharCode(97 + key - Key.KEYCODE_A);
  }
  if (key >= Key.KEYCODE_0 && key <= Key.KEYCODE_9) {
    return String(key - Key.KEYCODE_0);
  }
  if (key >= Key.KEYCODE_F1 && key <= Key.KEYCODE_F12) {
    return 'f' + (key - Key.KEYCODE_F1 + 1);
  }
  switch (key) {
    case Key.KEYCODE_CTRL_LEFT:
    case Key.KEYCODE_CTRL_RIGHT: return 'ctrl';
    case Key.KEYCODE_ALT_LEFT:
    case Key.KEYCODE_ALT_RIGHT: return 'alt';
    case Key.KEYCODE_SHIFT_LEFT:
    case Key.KEYCODE_SHIFT_RIGHT: return 'shift';
    case Key.KEYCODE_ESCAPE: return 'escape';
    case Key.KEYCODE_TAB: return 'tab';
    case Key.KEYCODE_INSERT: return 'insert';
    case Key.KEYCODE_ENTER:
    case Key.KEYCODE_NUMPAD_ENTER:
    case Key.KEYCODE_LINEFEED: return 'enter';
    case Key.KEYCODE_PLUS:
    case Key.KEYCODE_NUMPAD_ADD:
    case Key.KEYCODE_EQUALS: return '=';
    case Key.KEYCODE_NUMPAD_SUBTRACT:
    case Key.KEYCODE_MINUS: return '-';
    case Key.KEYCODE_SLASH: return '/';
    case Key.KEYCODE_COMMA: return ',';
    case Key.KEYCODE_PERIOD: return '.';
    case Key.KEYCODE_SPACE: return 'space';
    case Key.KEYCODE_GRAVE: return '`';
    case Key.KEYCODE_LEFT_BRACKET: return '[';
    case Key.KEYCODE_RIGHT_BRACKET: return ']';
    case Key.KEYCODE_BACKSLASH: return '\\';
    case Key.KEYCODE_APOSTROPHE: return '\'';
    case Key.KEYCODE_SEMICOLON: return ';';
    default: return '';
  }
}

// 系统可以只显示候选窗而不发送预编辑回调。先让输入法处理组词时的退格、回车和取消。
export function translateKey(event: KeyEvent, beforeIme: boolean, allowed: boolean): EditorEvent | undefined {
  const mod = modifiers(event);
  if (!mod) {
    return undefined;
  }
  const name = keyName(event);
  const pressed = event.type === KeyType.Down;
  const modifier = name === 'ctrl' || name === 'shift' || name === 'alt';
  const command = mod.command || mod.alt;
  if (modifier) {
    if (name !== 'ctrl' && beforeIme) {
      return undefined;
    }
  } else if (allowed && !command) {
    if (beforeIme) {
      return undefined;
    }
    if (name.length <= 1 || name === 'space') {
      const text = pressed ? printable(event, mod.shift) : '';
      if (text) {
        return { op: 'input', text };
      }
    }
  }
  if (!name) {
    return undefined;
  }
  return { op: 'key', name, pressed, ctrl: name === 'ctrl' ? pressed : mod.command,
    shift: name === 'shift' ? pressed : mod.shift, alt: name === 'alt' ? pressed : mod.alt };
}
