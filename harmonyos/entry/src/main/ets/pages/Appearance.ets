export class Colors {
  frame: string = '#E9EBEF';
  editor: string = '#FAFAFC';
  text: string = '#252A34';
  muted: string = '#606B80';
  faint: string = '#979FB0';
  divider: string = '#E4E6ED';
  chip: string = '#E6ECF8';
  hover: string = '#ECEEF3';
  accent: string = '#2863DE';
  rust: string = '#C84912';

  constructor(dark: boolean) {
    if (dark) {
      this.frame = '#14171B';
      this.editor = '#1C2027';
      this.text = '#E0E4EC';
      this.muted = '#B2BAC9';
      this.faint = '#858DA1';
      this.divider = '#313743';
      this.chip = '#293956';
      this.hover = '#2A303B';
      this.accent = '#8BACFF';
      this.rust = '#FF966A';
    }
  }
}

export function leaf(path: string): string {
  return path.substring(path.lastIndexOf('/') + 1);
}

@Component
export struct FileIcon {
  @Prop name: string;
  @Prop dark: boolean;
  build() {
    if (this.name.endsWith('.rs')) {
      Text('RS').fontSize(10).fontWeight(FontWeight.Medium)
        .fontColor(this.dark ? '#FF966A' : '#C84912').width(16).textAlign(TextAlign.Center)
    } else if (this.name.endsWith('.md')) {
      SymbolGlyph($r('sys.symbol.info_circle')).fontSize(13).fontColor(['#5881BB']).width(16)
    } else if (this.name.endsWith('.toml') || this.name.endsWith('.json') || this.name.endsWith('.json5')) {
      SymbolGlyph($r('sys.symbol.code_slash')).fontSize(14)
        .fontColor([this.dark ? '#FFB576' : '#B86919']).width(16)
    } else {
      SymbolGlyph($r('sys.symbol.doc_text')).fontSize(14)
        .fontColor([this.dark ? '#B2BAC9' : '#707B91']).width(16)
    }
  }
}
