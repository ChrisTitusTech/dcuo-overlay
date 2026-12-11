fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let path = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("fixture.def");
    std::fs::write(
        &path,
        "EXPORTS\n DcuoFixtureBoundary\n DcuoFixtureGuard\n DcuoFixtureDispatch\n DcuoFixtureCounts\n DcuoFixtureSelectTarget\n DcuoFixtureTargetCount\n DcuoFixtureActivity\n DcuoFixtureActivityCount\n DcuoFixtureRecovery\n",
    )
    .unwrap();
    let argument = if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        format!("/DEF:{}", path.display())
    } else {
        path.display().to_string()
    };
    println!("cargo:rustc-link-arg-bin=dcuo-native-fixture={argument}");
}
