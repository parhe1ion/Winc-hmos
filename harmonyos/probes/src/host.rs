fn main() -> anyhow::Result<()> {
    let helper = std::env::current_exe()?.with_file_name("helper");
    let passed = winc_probe::run(&std::env::temp_dir(), &helper, |line| println!("{line}"))?;
    anyhow::ensure!(passed, "存在未通过的验证项");
    Ok(())
}
