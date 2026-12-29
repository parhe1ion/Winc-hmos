import nativeEditor from 'libentry.so';
import { FileGrant } from './Files';
import { ImeEvent } from './Ime';

export interface DocumentTab {
  id: number;
  title: string;
  path: string;
  dirty: boolean;
  readonly: boolean;
  pending: boolean;
}

export interface Location {
  line: number;
  column: number;
  end: number;
}

export interface EntryRow extends Location {
  path: string;
  name: string;
  dir: boolean;
  depth: number;
  expanded: boolean;
  preview: string;
}

export class ProjectPage {
  mode: string = 'tree';
  total: number = 0;
  busy: boolean = false;
  truncated: boolean = false;
  error: string = '';
  rows: EntryRow[] = [];
}

interface Caret {
  x: number;
  y: number;
  height: number;
}

interface SelectionContext {
  text: string;
  start: number;
  end: number;
}

export interface EditorState {
  tabs: DocumentTab[];
  active: number;
  root: string;
  page: ProjectPage | null;
  busy: boolean;
  progress: number | null;
  elapsed: number;
  saved: number | null;
  restore: boolean;
  uris: string[];
  grants: number;
  line: number;
  column: number;
  count: number;
  language: string;
  encoding: string;
  ending: string;
  caret: Caret;
  ime: SelectionContext;
  composing: boolean;
  guard: string;
  dark: boolean;
  font: number;
  clipboard: string;
  error: string;
}

export interface EditorEvent extends ImeEvent {
  id?: number;
  discard?: boolean;
  guard?: string;
  kind?: string;
  x?: number;
  y?: number;
  lines?: number;
  cells?: number;
  dark?: boolean;
  font?: number;
  folder?: string;
  grants?: FileGrant[];
  grant?: FileGrant;
  destination?: FileGrant;
  path?: string;
  location?: Location;
  mode?: string;
  offset?: number;
  wait?: boolean;
  backwards?: boolean;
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
