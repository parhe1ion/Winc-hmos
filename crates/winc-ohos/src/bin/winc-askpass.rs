//! 鸿蒙由独立的随包程序转发 Git 和 SSH 的输入请求。

fn main() {
    std::process::exit(winc_app::ohos::run_askpass());
}
