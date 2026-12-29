import { KeyCode } from '@kit.InputKit';
import { EntryRow, ProjectPage } from '../platform/Bridge';
import { Colors, FileIcon, leaf } from './Appearance';

@Component
export struct ProjectTree {
  @Prop root: string;
  @Prop file: string;
  @Prop dark: boolean;
  @Prop page: ProjectPage;
  @Prop pageOffset: number;
  action: (name: string) => void = () => {};
  choose: (item: EntryRow) => void = () => {};

  private colors(): Colors {
    return new Colors(this.dark);
  }

  @Builder
  icon(symbol: Resource, label: string, action: string) {
    Button({ type: ButtonType.Normal }) {
      SymbolGlyph(symbol).fontSize(15).fontColor([this.colors().muted])
    }.width(29).height(27).borderRadius(7).backgroundColor(Color.Transparent)
    .accessibilityText(label).id('tree_' + action).focusable(false)
    .onClick(() => this.action(action))
  }

  @Builder
  entry(item: EntryRow) {
    Row({ space: 4 }) {
      if (item.dir) {
        SymbolGlyph(item.expanded ? $r('sys.symbol.chevron_down') : $r('sys.symbol.chevron_right'))
          .width(12).fontSize(10).fontColor([this.colors().faint])
        SymbolGlyph(item.expanded ? $r('sys.symbol.folder_fill') : $r('sys.symbol.folder'))
          .width(16).fontSize(14).fontColor([this.colors().muted])
      } else {
        Blank().width(12)
        FileIcon({ name: item.name, dark: this.dark })
      }
      Text(item.name).fontSize(13).fontColor(this.colors().text).maxLines(1).layoutWeight(1)
        .textOverflow({ overflow: TextOverflow.Ellipsis })
    }
    .width('100%').height(25).padding({ left: 6 + 15 * Math.min(item.depth, 9), right: 4 })
    .borderRadius(6).backgroundColor(this.file === this.root + '/' + item.path ? this.colors().chip : Color.Transparent)
    .onClick(() => this.choose(item))
  }

  build() {
    Column() {
      Row({ space: 3 }) {
        Text('W').fontSize(10).fontWeight(FontWeight.Medium).fontColor(Color.White).width(20).height(20)
          .textAlign(TextAlign.Center).backgroundColor('#4668DD').borderRadius(6)
        Text(leaf(this.root)).fontSize(14).fontColor(this.colors().text).fontWeight(FontWeight.Medium)
          .maxLines(1).layoutWeight(1).textOverflow({ overflow: TextOverflow.Ellipsis })
          .onClick(() => this.action('folder'))
        this.icon($r('sys.symbol.folder'), '打开文件夹', 'folder')
        this.icon($r('sys.symbol.doc_text'), '快速打开', 'quick')
        this.icon($r('sys.symbol.magnifyingglass'), '在文件中查找', 'search')
        this.icon($r('sys.symbol.arrow_clockwise'), '刷新项目', 'refresh')
      }.width('100%').height(39).padding({ left: 8 })
      List() {
        ForEach(this.page.rows, (item: EntryRow) => {
          ListItem() {
            this.entry(item)
          }
        }, (item: EntryRow) => item.path + ':' + item.depth + ':' + item.expanded + ':' + this.file + ':' + this.dark)
      }.layoutWeight(1).width('100%').scrollBar(BarState.Auto)
      if (this.page.busy || this.page.error.length > 0 || this.page.total > 200) {
        Row() {
          if (this.pageOffset > 0) {
            this.icon($r('sys.symbol.chevron_left'), '上一页', 'back')
          }
          Text(this.page.error || (this.page.busy ? '正在读取…' :
            (this.pageOffset + 1) + '–' + (this.pageOffset + this.page.rows.length) + ' / ' + this.page.total))
            .fontSize(12).fontColor(this.colors().muted).layoutWeight(1).textAlign(TextAlign.Center)
          if (this.pageOffset + 200 < this.page.total) {
            this.icon($r('sys.symbol.chevron_right'), '下一页', 'more')
          }
        }.height(32).width('100%')
      }
    }.width('100%').height('100%').padding({ left: 6, right: 6, bottom: 6 })
    .backgroundColor(this.colors().editor).borderRadius(10)
  }
}

@Component
export struct QueryBox {
  @Prop mode: string;
  @Prop dark: boolean;
  @Prop page: ProjectPage;
  @Prop pageOffset: number;
  @State query: string = '';
  @State current: number = 0;
  private list: Scroller = new Scroller();
  search: (query: string, backwards: boolean) => void = () => {};
  choose: (item: EntryRow) => void = () => {};
  action: (name: string) => void = () => {};

  private colors(): Colors {
    return new Colors(this.dark);
  }

  aboutToAppear(): void {
    setTimeout(() => this.getUIContext().getFocusController().requestFocus('queryText'), 40);
  }

  private submit(backwards: boolean): void {
    if (this.mode === 'find') {
      if (this.query.length > 0) {
        this.search(this.query, backwards);
      }
    } else if (this.current < this.page.rows.length) {
      this.choose(this.page.rows[this.current]);
    }
  }

  private handleKey(event: KeyEvent): boolean {
    if (event.type !== KeyType.Down) {
      return false;
    }
    const code = event.keyCode;
    if (code === KeyCode.KEYCODE_ESCAPE) {
      this.action('dismiss');
      return true;
    }
    if (code === KeyCode.KEYCODE_ENTER || code === KeyCode.KEYCODE_NUMPAD_ENTER) {
      this.submit(event.getModifierKeyState?.(['Shift']) ?? false);
      return true;
    }
    const count = this.page.rows.length;
    if (this.mode !== 'find' && count > 0 &&
      (code === KeyCode.KEYCODE_DPAD_UP || code === KeyCode.KEYCODE_DPAD_DOWN)) {
      this.current = (this.current + count + (code === KeyCode.KEYCODE_DPAD_UP ? -1 : 1)) % count;
      this.list.scrollToIndex(this.current, false, ScrollAlign.AUTO);
      return true;
    }
    return false;
  }

  @Builder
  result(item: EntryRow, index: number) {
    Row({ space: 7 }) {
      FileIcon({ name: item.name, dark: this.dark })
      if (this.mode === 'search') {
        Text(item.preview).fontSize(13).fontFamily('monospace').fontColor(this.colors().text)
          .layoutWeight(1).maxLines(1).textOverflow({ overflow: TextOverflow.Ellipsis })
        Text(item.name).fontSize(12).fontColor(this.colors().muted)
          .constraintSize({ maxWidth: '32%' }).maxLines(1)
        Text((item.line + 1).toString()).fontSize(12).fontColor(this.colors().faint)
      } else {
        Text(item.name).fontSize(13).fontColor(this.colors().text).maxLines(1).constraintSize({ maxWidth: '55%' })
        Text(item.path.substring(0, Math.max(0, item.path.lastIndexOf('/')))).fontSize(12)
          .fontColor(this.colors().faint).layoutWeight(1).maxLines(1).textOverflow({ overflow: TextOverflow.Ellipsis })
      }
    }.width('100%').height(28).padding({ left: 8, right: 8 }).borderRadius(6)
    .backgroundColor(this.current === index ? this.colors().chip : Color.Transparent)
    .onClick(() => this.choose(item))
  }

  build() {
    Column({ space: 6 }) {
      Row({ space: 8 }) {
        SymbolGlyph($r('sys.symbol.magnifyingglass')).fontSize(16).fontColor([this.colors().muted])
        TextInput({ text: this.query, placeholder: this.mode === 'quick' ? '快速打开文件' :
          (this.mode === 'find' ? '在当前文档中查找' : '在项目中查找') })
          .id('queryText').defaultFocus(true).fontSize(14).fontColor(this.colors().text)
          .layoutWeight(1).height(32).padding(0).backgroundColor(Color.Transparent)
          .onChange((value: string) => {
            this.query = value;
            this.current = 0;
            if (this.mode !== 'find') {
              this.search(value, false);
            }
          })
          .onKeyEvent((event: KeyEvent) => this.handleKey(event))
        if (this.mode === 'find') {
          SymbolGlyph($r('sys.symbol.chevron_up')).fontSize(16).fontColor([this.colors().muted])
            .onClick(() => this.submit(true))
          SymbolGlyph($r('sys.symbol.chevron_down')).fontSize(16).fontColor([this.colors().muted])
            .onClick(() => this.submit(false))
        } else {
          Text(this.page.busy ? '查找中…' : this.page.total + (this.page.truncated ? '+' : '') + ' 个结果')
            .fontSize(12).fontColor(this.colors().muted)
        }
        SymbolGlyph($r('sys.symbol.xmark')).fontSize(15).fontColor([this.colors().muted])
          .accessibilityText('关闭查找').onClick(() => this.action('dismiss'))
      }.width('100%').padding({ left: 8, right: 8 })
      if (this.mode !== 'find') {
        Divider().color(this.colors().divider)
        if (this.page.rows.length > 0) {
          List({ scroller: this.list }) {
            ForEach(this.page.rows, (item: EntryRow, index: number) => {
              ListItem() {
                this.result(item, index)
              }
            }, (item: EntryRow) => item.path + ':' + item.line + ':' + item.column + ':' + item.preview)
          }.width('100%').height(Math.min(280, this.page.rows.length * 28))
          Row({ space: 10 }) {
            if (this.pageOffset > 0) {
              Text('上一页').fontSize(12).fontColor(this.colors().accent).onClick(() => {
                this.current = 0;
                this.action('back');
              })
            }
            Text(this.page.rows[this.current]?.path ?? '').layoutWeight(1)
              .fontSize(12).fontColor(this.colors().muted).maxLines(1).textOverflow({ overflow: TextOverflow.Ellipsis })
            if (this.pageOffset + 200 < this.page.total) {
              Text('下一页').fontSize(12).fontColor(this.colors().accent).onClick(() => {
                this.current = 0;
                this.action('more');
              })
            }
          }.width('100%').height(24).padding({ left: 8, right: 8 })
        } else {
          Text(this.page.error || (this.page.busy ? '查找中…' : this.query.length ? '未找到匹配项' : '输入查找内容'))
            .fontSize(13).fontColor(this.colors().muted).height(60)
        }
      }
    }.width('68%').constraintSize({ maxWidth: this.mode === 'search' ? 752 : 554 })
    .padding(10).backgroundColor(this.colors().editor).borderRadius(12)
    .shadow({ radius: 24, color: '#33000000', offsetY: 6 })
  }
}
