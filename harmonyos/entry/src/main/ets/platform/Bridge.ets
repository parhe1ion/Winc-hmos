import nativeEditor from 'libentry.so';
import { FileGrant } from './Files';
import { ImeEvent } from './Ime';

export interface FilePanel {
  kind: string;
  name: string;
}

export interface ClipboardRequest {
  id: number;
  text: string | null;
}

export interface ImeContext {
  allowed: boolean;
  text: string;
  start: number;
  end: number;
  x: number;
  y: number;
  height: number;
}

export interface EditorState {
  loaded_ms: number | null;
  ime: ImeContext | null;
  panel: FilePanel | null;
  clipboard: ClipboardRequest | null;
  restore: boolean;
  restore_window: boolean;
  uris: string[];
  revoke: string[];
  delay: number;
  error: string;
  quit: boolean;
  changed: boolean;
}

export interface EditorEvent extends ImeEvent {
  id?: number;
  success?: boolean;
  active?: boolean;
  kind?: string;
  button?: string;
  x?: number;
  y?: number;
  dx?: number;
  dy?: number;
  first?: boolean;
  dark?: boolean;
  folder?: string;
  native_libs?: string;
  language?: string;
  grants?: FileGrant[];
  uris?: string[];
  grant?: FileGrant;
  wait?: boolean;
  ctrl?: boolean;
  shift?: boolean;
  alt?: boolean;
  pressed?: boolean;
}

export function dispatch(event: EditorEvent): EditorState {
  return JSON.parse(nativeEditor.dispatch(JSON.stringify(event))) as EditorState;
}

export class SurfaceController extends XComponentController {
  private context: UIContext;
  private changed: () => void;

  constructor(context: UIContext, changed: () => void) {
    super();
    this.context = context;
    this.changed = changed;
  }

  onSurfaceChanged(id: string, rect: SurfaceRect): void {
    nativeEditor.resize(BigInt(id), rect.surfaceWidth, rect.surfaceHeight, this.context.vp2px(100) / 100);
    this.changed();
  }

  onSurfaceDestroyed(): void {
    nativeEditor.detach();
  }

  redraw(): void {
    nativeEditor.redraw();
  }
}
