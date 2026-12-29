//! 动画测试所用的固定时钟。

use super::*;

#[cfg(feature = "embedded")]
#[test]
fn embedded_alert_schedules_frames_only_with_animations_enabled() {
    let mut app = App::for_test(Editor::default(), Config::default());
    assert!(app.clock(DIALOG_IN).is_none());
    app.host = Some(Default::default());
    app.track_card(Card::Alert, true);
    assert!(app.motion.alert_card.motion.is_some());
    let start = Instant::now();
    app.schedule_frame(start);
    assert_eq!(app.frame.next_frame, Some(start + app.frame.frame_interval));

    app.config.ui_animations = Some(false);
    app.track_card(Card::Alert, false);
    assert!(app.motion.alert_card.motion.is_none());
    app.schedule_frame(start);
    assert!(app.frame.next_frame.is_none());
}

impl Clock {
    /// 创建已用时间固定为 `at` 的时钟，仅用于测试。
    pub(in crate::app) fn frozen(at: Duration, duration: Duration) -> Clock {
        Clock {
            frozen: Some(at),
            ..Clock::new(duration)
        }
    }
}
