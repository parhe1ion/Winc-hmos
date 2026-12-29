import probe from 'libentry.so';

@Entry
@Component
struct Index {
  @State reportText: string = '';
  private timerId: number = -1;

  aboutToAppear(): void {
    this.refreshReport();
  }

  private refreshReport(): void {
    this.reportText = probe.results();
    if (!this.reportText.includes('END ')) {
      this.timerId = setTimeout((): void => this.refreshReport(), 200);
    }
  }

  aboutToDisappear(): void {
    clearTimeout(this.timerId);
  }

  build() {
    Scroll() {
      Column({ space: 18 }) {
        Text('Winc · 鸿蒙 PC 开发工具验证')
          .fontSize(24)
          .fontWeight(FontWeight.Bold)
        Text(this.reportText)
          .fontFamily('monospace')
          .fontSize(17)
          .lineHeight(27)
      }
      .alignItems(HorizontalAlign.Start)
      .padding(24)
    }
    .width('100%')
    .height('100%')
  }
}
