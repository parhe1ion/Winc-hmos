import { common } from '@kit.AbilityKit';
import { window } from '@kit.ArkUI';
import { pasteboard } from '@kit.BasicServicesKit';
import { KeyCode } from '@kit.InputKit';
import { hilog } from '@kit.PerformanceAnalysisKit';
import { FileGrant, pickFile, pickFolder, pickSaveAs, restoreGrant, revokeGrant } from '../platform/Files';
import { EditorIme, ImeEvent } from '../platform/Ime';
import { shortcut, fallbackKey } from '../platform/Keyboard';
import { dispatch, DocumentTab, EditorEvent, EditorState, EntryRow, ProjectPage, SurfaceController } from '../platform/Bridge';
import { Colors, FileIcon, leaf } from './Appearance';
import { ProjectTree, QueryBox } from './Project';

@Entry
@Component
struct Index {
  @State private model: EditorState = dispatch({ op: 'state' });
  @State private colors: Colors = new Colors(this.model.dark);
  @State private tree: ProjectPage = new ProjectPage();
  @State private results: ProjectPage = new ProjectPage();
  @State private sidebar: boolean = true;
  @State private mode: string = '';
  @State private pageOffset: number = 0;
  @State private treeOffset: number = 0;
  @State private ready: boolean = false;
  @State private windowWidth: number = 900;
  @State private notice: string = '';
  private host: common.UIAbilityContext = this.getUIContext().getHostContext() as common.UIAbilityContext;
  private win: window.Window | undefined = undefined;
  private controller: SurfaceController = new SurfaceController(this.getUIContext(), () => this.syncLayout());
  private ime: EditorIme = new EditorIme((event: ImeEvent) => this.send(event as EditorEvent), (name: string) => this.action(name));
  private editorX: number = 0;
  private editorY: number = 0;
  private pressed: boolean = false;
  private clickX: number = -1;
  private clickY: number = -1;
  private clickAt: number = 0;
  private clicks: number = 0;
  private polling: number = -1;
  private browsing: number = -1;
  private writing: number = -1;
  private debounce: number = -1;
  private timer: number = -1;
  private closeAfterSave: number = -1;
  private picking: boolean = false;
  private visiblePage: boolean = true;
  private query: string = '';
  private tabs: Scroller = new Scroller();

  private current(): DocumentTab {
    return this.model.tabs.find((d: DocumentTab) => d.id === this.model.active) ?? this.model.tabs[0];
  }

  private message(text: string): void {
    clearTimeout(this.timer);
    this.notice = text;
    this.timer = setTimeout(() => {
      this.notice = '';
    }, 4200);
  }

  private syncIme(): void {
    const state = this.model;
    const ui = this.getUIContext();
    const rect = this.win?.getWindowProperties().windowRect;
    this.ime.sync(state.ime.text, state.ime.start, state.ime.end,
      (rect?.left ?? 0) + ui.vp2px(this.editorX + state.caret.x),
      (rect?.top ?? 0) + ui.vp2px(this.editorY + state.caret.y),
      ui.vp2px(state.caret.height));
  }

  private syncLayout(): void {
    this.model = dispatch({ op: 'state' });
    this.syncIme();
  }

  private focusEditor(): void {
    if (this.mode || !this.ready || !this.visiblePage) {
      return;
    }
    this.getUIContext().getFocusController().requestFocus('editor');
    this.syncIme();
    this.ime.focus();
  }

  private flush(wait: boolean): boolean {
    clearTimeout(this.writing);
    if (!this.ready) {
      return true;
    }
    const result = dispatch({ op: 'checkpoint', wait });
    if (result.error) {
      this.message(result.error);
      return false;
    }
    return true;
  }

  private schedule(): void {
    clearTimeout(this.writing);
    this.writing = setTimeout(() => this.flush(false), 420);
  }

  private refresh(page: ProjectPage): void {
    clearTimeout(this.browsing);
    if (page.mode === 'tree') {
      this.tree = page;
    } else {
      this.results = page;
    }
    if (page.busy) {
      this.browsing = setTimeout(() => {
        this.send({ op: 'browse', mode: 'page', offset: page.mode === 'tree' ? this.treeOffset : this.pageOffset });
      }, 75);
    }
  }

  private send(event: EditorEvent): EditorState {
    const update = dispatch(event);
    if (update.error) {
      this.message(update.error);
      this.closeAfterSave = -1;
    }
    if (update.page) {
      this.refresh(update.page);
    }
    if (event.op === 'browse') {
      return update;
    }
    if (update.dark !== this.model.dark) {
      this.colors = new Colors(update.dark);
    }
    const changed = update.active !== this.model.active;
    this.model = update;
    this.syncIme();
    if (changed) {
      const index = update.tabs.findIndex((tab: DocumentTab) => tab.id === update.active);
      setTimeout((): void => { this.tabs.scrollToIndex(Math.max(index, 0), false, ScrollAlign.AUTO); }, 20);
    }
    if (update.busy) {
      if (this.polling === -1) {
        this.polling = setTimeout(() => {
          this.polling = -1;
          this.send({ op: 'poll' });
        }, 32);
      }
    } else if (event.op !== 'state' && event.op !== 'preview' && event.op !== 'boot') {
      this.schedule();
    }
    if (update.elapsed > 0) {
      hilog.info(0, 'WincCPUI', '后台打开文件耗时 %{public}d ms', update.elapsed);
    }
    if (update.saved !== null) {
      this.message('已保存');
      const id = update.saved;
      if (this.closeAfterSave === id) {
        this.closeAfterSave = -1;
        const tab = update.tabs.find((d: DocumentTab) => d.id === id);
        if (tab && !tab.dirty) {
          this.send({ op: 'close', id });
        }
      }
      this.flush(false);
    }
    return update;
  }

  private async start(): Promise<void> {
    try {
      const state = this.send({ op: 'boot', folder: this.host.filesDir });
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
    } catch (error) {
      this.message('工作区恢复失败，' + (error as Error).message);
    }
    this.ready = true;
    setTimeout(() => this.focusEditor(), 45);
  }

  private closing = async (): Promise<boolean> => {
    if (this.model.busy) {
      this.message('正在读写文件，请稍候再关闭');
      return true;
    }
    if (!this.flush(true)) {
      return true;
    }
    const dirty = this.model.tabs.find((tab: DocumentTab) => tab.dirty);
    if (!dirty) {
      return false;
    }
    this.send({ op: 'activate', id: dirty.id });
    this.closeTab(dirty);
    return true;
  };

  aboutToAppear(): void {
    this.win = this.host.windowStage.getMainWindowSync();
    this.win.on('windowWillClose', this.closing);
    this.start();
  }

  aboutToDisappear(): void {
    this.win?.off('windowWillClose', this.closing);
    this.ime.blur();
    this.flush(true);
    clearTimeout(this.polling);
    clearTimeout(this.browsing);
    clearTimeout(this.debounce);
    clearTimeout(this.timer);
    this.win = undefined;
  }

  onPageShow(): void {
    this.visiblePage = true;
    this.controller.redraw();
    this.focusEditor();
  }

  onPageHide(): void {
    this.visiblePage = false;
    this.ime.blur();
    this.flush(true);
  }

  onBackPress(): boolean {
    if (this.mode) {
      this.dismiss();
      return true;
    }
    if (this.model.composing) {
      this.send({ op: 'cancel' });
      return true;
    }
    if (this.model.tabs.some((tab: DocumentTab) => tab.dirty) || this.model.busy) {
      this.closing();
      return true;
    }
    this.flush(true);
    return false;
  }

  private async pick(folder: boolean): Promise<void> {
    if (this.picking) {
      return;
    }
    this.picking = true;
    this.ime.blur();
    try {
      const grant = folder ? await pickFolder(this.host) : await pickFile(this.host);
      if (grant) {
        this.send({ op: folder ? 'folder' : 'open', grant });
        if (folder) {
          this.sidebar = true;
          this.treeOffset = 0;
        }
        if (!grant.persistent) {
          this.message('仅本次访问有效，重启后请重新选择');
        }
      }
    } catch (error) {
      this.message('打开失败，' + (error as Error).message);
    } finally {
      this.picking = false;
      this.focusEditor();
    }
  }

  private async save(tab: DocumentTab, saveAs: boolean, close: boolean = false): Promise<void> {
    if (this.picking) {
      return;
    }
    this.picking = true;
    try {
      let destination: FileGrant | undefined = undefined;
      if (saveAs || !tab.path) {
        this.ime.blur();
        const name = tab.path || tab.title === 'selection.rs' ? tab.title : 'untitled.txt';
        destination = await pickSaveAs(this.host, leaf(name));
        if (!destination) {
          return;
        }
      }
      this.closeAfterSave = close ? tab.id : -1;
      this.send({ op: 'save', id: tab.id, destination });
    } catch (error) {
      this.message('保存失败，' + (error as Error).message);
    } finally {
      this.picking = false;
      this.focusEditor();
    }
  }

  private closeTab(tab: DocumentTab): void {
    if (!tab.dirty) {
      this.send({ op: 'close', id: tab.id });
      this.focusEditor();
      return;
    }
    this.getUIContext().showAlertDialog({
      title: '要保存对“' + tab.title + '”的修改吗？',
      message: '放弃修改后，未保存的内容将丢失。',
      buttons: [
        { value: '取消', action: () => this.focusEditor() },
        { value: '放弃修改', fontColor: '#C63239', action: () => {
          this.send({ op: 'close', id: tab.id, discard: true });
          this.flush(true);
          this.focusEditor();
        } },
        { value: '保存', action: () => this.save(tab, false, true) }
      ]
    });
  }

  private async forget(): Promise<void> {
    const result = this.send({ op: 'forget' });
    if (result.error) {
      return;
    }
    let failed = 0;
    for (const uri of result.uris) {
      try {
        await revokeGrant(uri);
      } catch {
        failed++;
      }
    }
    this.message(failed === 0 ? '已清除文件授权' : 'Winc 已清除记录，部分系统授权撤销失败');
    this.focusEditor();
  }

  private async clipboard(action: string): Promise<void> {
    const board = pasteboard.getSystemPasteboard();
    const guard = this.model.guard;
    try {
      if (action === 'paste') {
        const text = (await board.getData()).getPrimaryText();
        if (text) {
          this.send({ op: 'paste', guard, text });
        }
      } else {
        const result = this.send({ op: 'copy' });
        if (result.error || !result.clipboard) {
          return;
        }
        await board.setData(pasteboard.createData(pasteboard.MIMETYPE_TEXT_PLAIN, result.clipboard));
        if (action === 'cut') {
          this.send({ op: 'cut', guard: result.guard });
        }
      }
    } catch {
      this.message(action === 'paste' ? '无法读取剪贴板，请使用粘贴按钮' : '写入剪贴板失败，原文已保留');
    }
    this.focusEditor();
  }


  private showQuery(mode: string): void {
    if (mode !== 'find' && !this.model.root) {
      this.message('请先打开项目文件夹');
      this.pick(true);
      return;
    }
    this.ime.blur();
    this.query = '';
    this.mode = mode;
    this.pageOffset = 0;
    this.results = new ProjectPage();
    if (mode !== 'find') {
      this.send({ op: 'browse', mode });
    }
  }

  private dismiss(): void {
    clearTimeout(this.debounce);
    if (this.mode !== 'find') {
      this.send({ op: 'browse', mode: 'tree', offset: this.treeOffset });
    }
    this.mode = '';
    this.results = new ProjectPage();
    setTimeout(() => this.focusEditor(), 16);
  }

  private search(text: string, backwards: boolean): void {
    if (this.mode === 'find') {
      this.send({ op: 'find', text, backwards });
      return;
    }
    this.query = text;
    this.pageOffset = 0;
    this.results = new ProjectPage();
    clearTimeout(this.browsing);
    clearTimeout(this.debounce);
    this.debounce = setTimeout(() => {
      if (this.mode === 'quick' || this.mode === 'search') {
        this.send({ op: 'browse', mode: this.mode, text: this.query });
      }
    }, 95);
  }

  private choose(item: EntryRow): void {
    if (item.dir) {
      this.send({ op: 'browse', mode: 'toggle', text: item.path, offset: this.treeOffset });
      return;
    }
    this.send({ op: 'pick', path: item.path, location: this.mode === 'search' ? item : undefined });
    if (this.mode) {
      this.dismiss();
    } else {
      this.focusEditor();
    }
  }

  private action(name: string): void {
    if (!this.ready) {
      return;
    }
    const tab = this.current();
    switch (name) {
      case 'new':
        this.send({ op: 'new' });
        break;
      case 'open':
      case 'folder':
        this.pick(name === 'folder');
        return;
      case 'save':
      case 'saveAs':
        this.save(tab, name === 'saveAs');
        return;
      case 'close':
        this.closeTab(tab);
        return;
      case 'previous':
      case 'next':
        const list = this.model.tabs;
        const index = list.findIndex((item: DocumentTab) => item.id === this.model.active);
        this.send({ op: 'activate', id: list[(index + (name === 'next' ? 1 : -1) + list.length) % list.length].id });
        break;
      case 'paste':
      case 'cut':
      case 'copy':
        this.clipboard(name);
        return;
      case 'quick':
      case 'search':
      case 'find':
        this.showQuery(name);
        return;
      case 'dismiss':
        this.dismiss();
        return;
      case 'sidebar':
        if (!this.model.root) {
          this.pick(true);
          return;
        }
        this.sidebar = !this.sidebar;
        break;
      case 'refresh':
        this.treeOffset = 0;
        this.send({ op: 'browse', mode: 'refresh' });
        return;
      case 'more':
      case 'back':
        const step = name === 'more' ? 200 : -200;
        if (this.mode) {
          this.pageOffset = Math.max(0, this.pageOffset + step);
        } else {
          this.treeOffset = Math.max(0, this.treeOffset + step);
        }
        this.send({ op: 'browse', mode: 'page', offset: this.mode ? this.pageOffset : this.treeOffset });
        return;
      case 'theme':
        this.send({ op: 'theme', dark: !this.model.dark });
        break;
      case 'zoomIn':
      case 'zoomOut':
      case 'zoomReset':
        this.send({ op: 'zoom', font: name === 'zoomReset' ? 15 : this.model.font + (name === 'zoomIn' ? 1 : -1) });
        break;
      case 'forget':
        this.getUIContext().showAlertDialog({
          title: '清除所有文件授权？',
          message: '这会关闭已打开的文件和项目，保留未命名的草稿。再次访问时需要重新选择。',
          primaryButton: { value: '取消', action: () => this.focusEditor() },
          secondaryButton: { value: '清除授权', action: () => this.forget() }
        });
        return;
      default:
        this.send({ op: 'edit', name });
        break;
    }
    this.focusEditor();
  }

  private beforeKey(event: KeyEvent): boolean {
    const name = shortcut(event);
    if (name && !this.mode) {
      this.action(name);
      return true;
    }
    return false;
  }

  private handleKey(event: KeyEvent): boolean {
    if (event.keyCode === KeyCode.KEYCODE_ESCAPE && event.type === KeyType.Down) {
      this.send({ op: 'cancel' });
      return true;
    }
    if (this.beforeKey(event)) {
      return true;
    }
    const edit = fallbackKey(event);
    if (!edit || this.mode) {
      return false;
    }
    this.send(edit as EditorEvent);
    return true;
  }

  private pointer(kind: string, x: number, y: number, extend: boolean): void {
    if (!this.ready || this.mode) {
      return;
    }
    if (kind === 'down') {
      this.focusEditor();
      this.pressed = true;
      const now = Date.now();
      const repeated = now - this.clickAt < 360 && Math.abs(x - this.clickX) < 4 && Math.abs(y - this.clickY) < 4;
      this.clicks = repeated ? this.clicks % 3 + 1 : 1;
      this.clickAt = now;
      this.clickX = x;
      this.clickY = y;
      if (this.clicks === 2) {
        kind = 'word';
      } else if (this.clicks === 3) {
        kind = 'line';
      }
    } else if (!this.pressed) {
      return;
    } else if (kind === 'up') {
      this.pressed = false;
    }
    this.send({ op: 'pointer', kind, x, y, extend });
  }

  private mouse(event: MouseEvent): void {
    if (event.action === MouseAction.Press && event.button === MouseButton.Left) {
      this.pointer('down', event.x, event.y, event.getModifierKeyState?.(['Shift']) ?? false);
    } else if (event.action === MouseAction.Move && this.pressed) {
      this.pointer('move', event.x, event.y, false);
    } else if (event.action === MouseAction.Release || event.action === MouseAction.CANCEL) {
      this.pointer('up', event.x, event.y, false);
    }
  }

  private touch(event: TouchEvent): void {
    if (event.source === SourceType.Mouse) {
      return;
    }
    const point = event.changedTouches[0] ?? event.touches[0];
    if (!point) {
      return;
    }
    const kind = event.type === TouchType.Down ? 'down' : (event.type === TouchType.Move ? 'move' : 'up');
    this.pointer(kind, point.x, point.y, false);
  }

  private axis(event: AxisEvent): void {
    if (event.action !== AxisAction.UPDATE) {
      return;
    }
    const dy = Math.sign(event.getVerticalAxisValue());
    const dx = Math.sign(event.getHorizontalAxisValue());
    if (event.getModifierKeyState?.(['Ctrl']) && dy) {
      this.action(dy > 0 ? 'zoomOut' : 'zoomIn');
      return;
    }
    const horizontal = event.getModifierKeyState?.(['Shift']) ?? false;
    if (dx || dy) {
      this.send({ op: 'scroll', lines: horizontal ? 0 : dy * 3, cells: (horizontal ? dy : dx) * 5 });
    }
  }

  @Builder
  command(label: string, name: string, keys: string) {
    MenuItem({ content: label, labelInfo: keys }).onClick(() => this.action(name))
  }

  @Builder
  editMenu() {
    Menu() {
      this.command('撤销', 'undo', 'Ctrl+Z')
      this.command('重做', 'redo', 'Ctrl+Y')
      this.command('剪切', 'cut', 'Ctrl+X')
      this.command('复制', 'copy', 'Ctrl+C')
      this.command('粘贴', 'paste', 'Ctrl+V')
      this.command('全选', 'all', 'Ctrl+A')
      this.command('查找', 'find', 'Ctrl+F')
      this.command('切换行注释', 'comment', 'Ctrl+/')
      this.command('格式化 JSON', 'format', 'Shift+Alt+F')
    }
  }

  @Builder
  options() {
    Menu() {
      this.command('新建文件', 'new', 'Ctrl+N')
      this.command('打开文件', 'open', 'Ctrl+O')
      this.command('打开文件夹', 'folder', 'Ctrl+Shift+O')
      this.command('保存', 'save', 'Ctrl+S')
      this.command('另存为', 'saveAs', 'Ctrl+Shift+S')
      this.command('快速打开', 'quick', 'Ctrl+P')
      this.command('在文件中查找', 'search', 'Ctrl+Shift+F')
      this.command('格式化 JSON', 'format', 'Shift+Alt+F')
      this.command(this.model.dark ? '切换到浅色' : '切换到深色', 'theme', '')
      this.command('放大字号', 'zoomIn', 'Ctrl++')
      this.command('缩小字号', 'zoomOut', 'Ctrl+−')
      this.command('重置字号', 'zoomReset', 'Ctrl+0')
      if (this.model.grants > 0) {
        this.command('清除文件授权', 'forget', '')
      }
    }
  }


  @Builder
  tool(symbol: Resource, name: string, title: string) {
    Button({ type: ButtonType.Normal }) {
      SymbolGlyph(symbol).fontSize(16).fontColor([this.colors.muted])
    }.id(name).width(30).height(28).borderRadius(6).backgroundColor(Color.Transparent)
    .focusable(false).accessibilityText(title)
    .onClick(() => this.action(name))
  }

  @Builder
  tab(item: DocumentTab) {
    Row({ space: 5 }) {
      FileIcon({ name: item.title, dark: this.model.dark })
      Text(item.title).fontSize(13).fontColor(this.model.active === item.id ? this.colors.text : this.colors.muted)
        .maxLines(1).textOverflow({ overflow: TextOverflow.Ellipsis }).constraintSize({ maxWidth: 166 })
      if (item.pending) {
        LoadingProgress().width(13).height(13).color(this.colors.accent)
      }
      Button({ type: ButtonType.Normal }) {
        if (item.dirty) {
          Circle().width(7).height(7).fill(this.colors.accent)
        } else {
          SymbolGlyph($r('sys.symbol.xmark')).fontSize(10).fontColor([this.colors.faint])
        }
      }.width(18).height(22).borderRadius(5).backgroundColor(Color.Transparent).focusable(false)
      .id('close-' + item.id).accessibilityText('关闭 ' + item.title)
      .onClick(() => this.closeTab(item))
    }.height(28).padding({ left: 9, right: 4 }).borderRadius(7)
    .backgroundColor(this.model.active === item.id ? this.colors.chip : Color.Transparent)
    .id('tab-' + item.id)
    .onClick(() => {
      this.send({ op: 'activate', id: item.id });
      this.focusEditor();
    })
  }

  @Builder
  header() {
    Row({ space: 3 }) {
      this.tool($r('sys.symbol.list_bullet'), 'sidebar', '项目侧栏')
      this.tool($r('sys.symbol.folder'), 'folder', '打开文件夹')
      this.tool($r('sys.symbol.doc_text'), 'open', '打开文件')
      Divider().vertical(true).height(16).color(this.colors.divider).margin({ left: 3, right: 3 })
      List({ space: 4, scroller: this.tabs }) {
        ForEach(this.model.tabs, (item: DocumentTab) => {
          ListItem() {
            this.tab(item)
          }
        }, (item: DocumentTab) => item.id + ':' + item.title + ':' + item.dirty + ':' + item.pending + ':' +
          (this.model.active === item.id) + ':' + this.model.dark)
        ListItem() {
          this.tool($r('sys.symbol.plus'), 'new', '新建文件')
        }
      }.listDirection(Axis.Horizontal).layoutWeight(1).height(30).scrollBar(BarState.Off).alignListItem(ListItemAlign.Center)
      if (this.windowWidth > 800) {
        this.tool($r('sys.symbol.magnifyingglass'), 'find', '查找')
        this.tool($r('sys.symbol.arrowshape_turn_up_left'), 'undo', '撤销')
        this.tool($r('sys.symbol.rectangle_on_rectangle'), 'copy', '复制')
        PasteButton({ icon: PasteIconStyle.LINES, buttonType: ButtonType.Normal })
          .width(30).height(28).padding(5).iconColor(this.colors.muted).iconSize(16)
          .backgroundColor(this.colors.editor).borderRadius(6)
          .onClick((_event: ClickEvent, result: PasteButtonOnClickResult) => {
            if (result === PasteButtonOnClickResult.SUCCESS) {
              this.clipboard('paste');
            } else {
              this.message('无法获得剪贴板授权');
            }
          })
      }
      Button('保存', { type: ButtonType.Normal }).fontSize(13).fontColor(this.colors.accent)
        .backgroundColor(this.colors.chip).padding({ left: 10, right: 10 }).height(27).borderRadius(7)
        .focusable(false).id('save').onClick(() => this.action('save'))
      Button({ type: ButtonType.Normal }) {
        SymbolGlyph($r('sys.symbol.more')).fontColor([this.colors.muted]).fontSize(17)
      }.height(28).width(30).backgroundColor(Color.Transparent).borderRadius(6).id('options')
      .focusable(false).accessibilityText('文件与设置').bindMenu(this.options)
    }.width('100%').height(40).padding({ left: 6, right: 6 })
  }

  @Builder
  editor() {
    Column() {
      this.header()
      XComponent({ type: XComponentType.SURFACE, controller: this.controller })
        .id('editor').width('100%').layoutWeight(1).focusable(true).defaultFocus(true).focusOnTouch(true)
        .onFocus(() => {
          if (this.ready && this.mode.length === 0) {
            this.syncIme();
            this.ime.focus();
          }
        })
        .onBlur(() => {
          this.pressed = false;
          this.ime.blur();
        })
        .onAreaChange((_old: Area, area: Area) => {
          this.editorX = Number(area.globalPosition.x);
          this.editorY = Number(area.globalPosition.y);
          this.syncIme();
        })
        .onMouse((event: MouseEvent) => this.mouse(event))
        .onTouch((event: TouchEvent) => this.touch(event))
        .onAxisEvent((event: AxisEvent) => this.axis(event))
        .onKeyPreIme((event: KeyEvent) => this.beforeKey(event))
        .onKeyEvent((event: KeyEvent) => this.handleKey(event))
        .bindContextMenu(this.editMenu, ResponseType.RightClick)
    }.height('100%').backgroundColor(this.colors.editor).borderRadius(10).clip(true)
  }

  @Builder
  footer() {
    Row({ space: 14 }) {
      Text(this.notice || (this.model.busy ? (this.model.progress !== null ?
        '正在打开 ' + Math.floor(this.model.progress * 100) + '%' : '读写文件中…') :
        (this.current().path || this.current().title)))
        .fontSize(12).fontColor(this.notice ? this.colors.accent : this.colors.muted).layoutWeight(1)
        .textOverflow({ overflow: TextOverflow.Ellipsis }).maxLines(1).id('file-status')
      if (this.current().readonly) {
        Text('只读').fontSize(12).fontColor(this.colors.muted)
      }
      Text(this.model.line + ':' + this.model.column).fontSize(12).fontColor(this.colors.muted).id('cursor-status')
      if (this.windowWidth > 560) {
        Text(this.model.ending).fontSize(12).fontColor(this.colors.muted)
        Text(this.model.encoding).fontSize(12).fontColor(this.colors.muted)
        Text(this.model.language).fontSize(12).fontColor(this.colors.muted)
        SymbolGlyph($r('sys.symbol.gearshape')).fontSize(15).fontColor([this.colors.muted])
          .accessibilityText('设置').bindMenu(this.options)
      }
    }.height(26).width('100%').padding({ left: 9, right: 11 })
  }

  build() {
    Stack({ alignContent: Alignment.Top }) {
      Column() {
        Row({ space: 6 }) {
          if (this.sidebar && this.model.root.length > 0 && this.windowWidth > 650) {
            ProjectTree({
              root: this.model.root, file: this.current().path, dark: this.model.dark, page: this.tree,
              pageOffset: this.treeOffset,
              action: (name: string) => this.action(name), choose: (item: EntryRow) => this.choose(item)
            }).width(Math.min(285, this.windowWidth * 0.265)).height('100%')
          }
          Column() {
            this.editor()
          }.layoutWeight(1).height('100%')
        }.width('100%').layoutWeight(1)
        this.footer()
      }.padding({ left: 6, right: 6, top: 6 }).width('100%').height('100%')
      .backgroundColor(this.colors.frame).enabled(this.ready)
      if (this.mode.length > 0) {
        Column().width('100%').height('100%').onClick(() => this.dismiss())
        QueryBox({
          mode: this.mode, dark: this.model.dark, page: this.results, pageOffset: this.pageOffset,
          action: (name: string) => this.action(name),
          search: (text: string, backwards: boolean) => this.search(text, backwards),
          choose: (item: EntryRow) => this.choose(item)
        }).margin({ top: 52 })
      }
    }.width('100%').height('100%')
    .onAreaChange((_old: Area, area: Area) => {
      this.windowWidth = Number(area.width);
    })
  }
}
