import preview from 'libentry.so';

class PreviewController extends XComponentController {
  constructor(context: UIContext) {
    super();
    this.context = context;
  }

  private context: UIContext;

  onSurfaceChanged(surfaceId: string, rect: SurfaceRect): void {
    preview.resize(BigInt(surfaceId), rect.surfaceWidth, rect.surfaceHeight, this.context.vp2px(100) / 100);
  }

  onSurfaceDestroyed(): void {
    preview.detach();
  }
}

@Entry
@Component
struct Index {
  private controller: PreviewController = new PreviewController(this.getUIContext());

  onPageShow(): void {
    preview.redraw(0, -1);
  }

  build() {
    Column() {
      XComponent({ type: XComponentType.SURFACE, controller: this.controller })
        .width('100%')
        .height('100%')
        .onClick((event: ClickEvent) => {
          preview.redraw(0, event.y);
        })
        .onAxisEvent((event: AxisEvent) => {
          const delta = event.getVerticalAxisValue();
          if (event.action === AxisAction.UPDATE && delta !== 0) {
            preview.redraw(delta > 0 ? 3 : -3, -1);
          }
        })
    }
    .width('100%')
    .height('100%')
  }
}
