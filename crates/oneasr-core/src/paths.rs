use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const MODELS_DIR: &str = "models";

pub const OUTPUT_DIR: &str = "output";

pub const RUNS_DIR: &str = "runs";

pub const SETTINGS_FILE: &str = "settings.json";
/// 作用域内的「安装目录旧设置」占位名：有作用域时安装目录的旧设置不参与读取，
/// 这里给一个不会存在的同名位置。
pub const INSTALL_SETTINGS_FILE: &str = "install-settings.json";

pub const HOTWORDS_FILE: &str = "hotword.json";
/// 场景预设的收藏与分类偏好（与自定义预设分开，不动用户样式与存档）。
pub const SUBTITLE_PRESETS_UI_FILE: &str = "subtitle_presets_ui.json";

const APP_DIR_NAME: &str = "OneAsr";

const APP_DIR_NAME_XDG: &str = "oneasr";

pub const DATA_ROOT_ENV: &str = "ONEASR_DATA_DIR";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    MacOs,

    Xdg,
}

impl Platform {
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Xdg
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataEnv {
    pub local_app_data: Option<OsString>,

    pub xdg_data_home: Option<OsString>,

    pub home: Option<OsString>,
}

impl DataEnv {
    pub fn from_process() -> Self {
        Self {
            local_app_data: env_var("LOCALAPPDATA"),
            xdg_data_home: env_var("XDG_DATA_HOME"),
            home: env_var("HOME").or_else(|| env_var("USERPROFILE")),
        }
    }
}

pub fn user_data_base(platform: Platform, env: &DataEnv) -> Option<PathBuf> {
    match platform {
        Platform::Windows => {
            nonempty(&env.local_app_data).map(|base| PathBuf::from(base).join(APP_DIR_NAME))
        }
        Platform::MacOs => nonempty(&env.home).map(|home| {
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join(APP_DIR_NAME)
        }),
        Platform::Xdg => {
            let base = match nonempty(&env.xdg_data_home) {
                Some(xdg) => PathBuf::from(xdg),
                None => PathBuf::from(nonempty(&env.home)?)
                    .join(".local")
                    .join("share"),
            };
            Some(base.join(APP_DIR_NAME_XDG))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataRootSource {
    Explicit,

    Portable,

    UserData,
}

impl DataRootSource {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Explicit => "explicit",
            Self::Portable => "portable",
            Self::UserData => "user-data",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataRoot {
    pub path: PathBuf,
    pub source: DataRootSource,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataRootError(String);

impl DataRootError {
    fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }

    pub fn message(&self) -> &str {
        &self.0
    }

    fn missing_base(platform: Platform) -> Self {
        let base = match platform {
            Platform::Windows => "%LOCALAPPDATA%",
            Platform::MacOs => "$HOME",
            Platform::Xdg => "neither $XDG_DATA_HOME nor $HOME",
        };
        Self::new(format!(
            "the install directory is not writable and {base} is not set, so there is nowhere to keep models/, output/ or runs/"
        ))
    }
}

impl std::fmt::Display for DataRootError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DataRootError {}

pub fn resolve_data_root(
    install_dir: &Path,
    install_writable: bool,
    explicit: Option<&Path>,
    platform: Platform,
    env: &DataEnv,
) -> Result<DataRoot, DataRootError> {
    if let Some(dir) = explicit {
        return Ok(DataRoot {
            path: dir.to_path_buf(),
            source: DataRootSource::Explicit,
        });
    }
    if install_writable {
        return Ok(DataRoot {
            path: install_dir.to_path_buf(),
            source: DataRootSource::Portable,
        });
    }
    match user_data_base(platform, env) {
        Some(path) => Ok(DataRoot {
            path,
            source: DataRootSource::UserData,
        }),
        None => Err(DataRootError::missing_base(platform)),
    }
}

pub fn choose_model_dir(
    data_root: &Path,
    install_dir: &Path,
    source: DataRootSource,
    model_name: &str,
    data_has_model: bool,
    install_has_model: bool,
) -> PathBuf {
    let data_model = data_root.join(MODELS_DIR).join(model_name);
    if data_has_model || source == DataRootSource::Explicit || !install_has_model {
        return data_model;
    }
    install_dir.join(MODELS_DIR).join(model_name)
}

pub fn output_dir_under(root: &Path) -> PathBuf {
    root.join(OUTPUT_DIR)
}

pub fn media_stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "out".into())
}

pub fn output_srt_path(output_dir: &Path, media_stem: &str) -> PathBuf {
    output_path(output_dir, media_stem, "srt")
}

pub fn output_path(output_dir: &Path, media_stem: &str, ext: &str) -> PathBuf {
    let stem = if media_stem.is_empty() {
        "out"
    } else {
        media_stem
    };
    output_dir.join(format!("{stem}.{ext}"))
}

pub fn redact_prefix(text: &str, home: &Path) -> String {
    let native = home.display().to_string();
    if native.is_empty() {
        return text.to_string();
    }
    let mut out = text.replace(&native, "~");

    let slashed = native.replace('\\', "/");
    if slashed != native {
        out = out.replace(&slashed, "~");
    }
    out
}

fn env_var(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|v| !v.is_empty())
}

fn nonempty(value: &Option<OsString>) -> Option<&OsString> {
    value.as_ref().filter(|v| !v.is_empty())
}

pub fn set_data_root_override(dir: impl Into<PathBuf>) {
    let _ = DATA_ROOT_OVERRIDE.set(Ok(DataRoot {
        path: dir.into(),
        source: DataRootSource::Explicit,
    }));
}

fn explicit_data_dir() -> Option<PathBuf> {
    env_var(DATA_ROOT_ENV).map(PathBuf::from)
}

pub fn data_root() -> &'static Result<DataRoot, DataRootError> {
    if let Some(root) = DATA_ROOT_OVERRIDE.get() {
        return root;
    }
    static ROOT: OnceLock<Result<DataRoot, DataRootError>> = OnceLock::new();
    ROOT.get_or_init(|| {
        let install = crate::model::resolve_app_root_dir();
        let explicit = explicit_data_dir();

        let writable = explicit.is_none() && crate::model::probe_writable(&install).is_ok();
        resolve_data_root(
            &install,
            writable,
            explicit.as_deref(),
            Platform::current(),
            &DataEnv::from_process(),
        )
    })
}

thread_local! {
    /// 作用域数据根：同一进程内可以有多份（例如每个测试用例一份）。
    /// 有了它，「落盘状态」按作用域隔开：作用域内的 settings.json /
    /// hotword.json / tasks/ 互不可见。进程级数据根仍然兜着后台线程——
    /// 它们没有用例作用域可用。
    static SCOPED_DATA_ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// 设定当前线程的数据根作用域；传 None 回到进程级数据根。
pub fn set_scoped_data_root(dir: Option<PathBuf>) {
    SCOPED_DATA_ROOT.with(|slot| *slot.borrow_mut() = dir);
}

/// 当前线程的数据根作用域。
pub fn scoped_data_root() -> Option<PathBuf> {
    SCOPED_DATA_ROOT.with(|slot| slot.borrow().clone())
}

/// 在另一作用域里运行一段闭包，跑完把调用线程先前的作用域还回去。
/// 后台线程没有发起方的线程本地作用域：spawn 点先在发起线程捕获
/// `scoped_data_root()`，进线程后用本函数包住主体，线程池线程不会
/// 被上一份工作留下的作用域污染。
pub fn run_with_scoped_data_root<T>(root: Option<PathBuf>, f: impl FnOnce() -> T) -> T {
    struct Guard(Option<PathBuf>);
    impl Drop for Guard {
        fn drop(&mut self) {
            set_scoped_data_root(self.0.take());
        }
    }
    let guard = Guard(scoped_data_root());
    set_scoped_data_root(root);
    let out = f();
    drop(guard);
    out
}

pub fn data_dir() -> PathBuf {
    // 作用域优先：作用域里的落盘状态与进程级的互不可见。
    if let Some(dir) = scoped_data_root() {
        return dir;
    }
    match data_root() {
        Ok(root) => root.path.clone(),
        Err(_) => crate::model::resolve_app_root_dir(),
    }
}

/// 当前生效的数据根来源：存在线程作用域时一律视为显式隔离目录，
/// 避免 `resolve_model_dir` 等解析函数再回退到安装目录或开发者本机 `models/`。
pub fn effective_data_root_source() -> DataRootSource {
    if scoped_data_root().is_some() {
        return DataRootSource::Explicit;
    }
    data_root()
        .as_ref()
        .map(|root| root.source)
        .unwrap_or(DataRootSource::Portable)
}

pub fn models_root() -> PathBuf {
    data_dir().join(MODELS_DIR)
}

pub fn default_output_dir() -> PathBuf {
    data_dir().join(OUTPUT_DIR)
}

pub fn subtitle_presets_path() -> PathBuf {
    data_dir().join("subtitle_presets.json")
}

pub fn subtitle_presets_ui_path() -> PathBuf {
    data_dir().join(SUBTITLE_PRESETS_UI_FILE)
}

pub fn settings_path() -> PathBuf {
    data_dir().join(SETTINGS_FILE)
}

/// 设置文件的位置。没有可用的数据根时为 None。
pub fn settings_file() -> Option<PathBuf> {
    if scoped_data_root().is_some() {
        return Some(settings_path());
    }
    data_root().is_ok().then(settings_path)
}

pub fn install_settings_path() -> PathBuf {
    // 有作用域时，安装目录里的旧设置不参与读取：那是产品给「便携模式」准备的，
    // 测试里读到它等于把开发者本机的设置带进用例。作用域内给一个不会存在的
    // 位置，「读不到就回退」的语义保持原样。
    if let Some(dir) = scoped_data_root() {
        return dir.join(INSTALL_SETTINGS_FILE);
    }
    crate::model::resolve_app_root_dir().join(SETTINGS_FILE)
}

pub fn hotwords_path() -> PathBuf {
    data_dir().join(HOTWORDS_FILE)
}

pub const FONTS_DIR: &str = "fonts";

/// 字幕字体目录。libass 的 `fontsdir` 只认一个目录，所以内置字体和用户
/// 丢进来的 `.ttf` / `.otf` 都放在这里。
pub fn fonts_dir() -> PathBuf {
    data_dir().join(FONTS_DIR)
}

/// 保证 `data_root/fonts` 存在，并在安装目录与数据目录不是同一处时，
/// 把安装包里还没有的 `.ttf` / `.otf` 补进来。已有同名文件不覆盖
/// （用户替换过的字体留着）。同一目录不自己拷自己。
pub fn resolve_fonts_dir(app_root: Option<&Path>, data_root: &Path) -> PathBuf {
    ensure_fonts_dir(app_root, data_root)
}

pub fn ensure_fonts_dir(app_root: Option<&Path>, data_root: &Path) -> PathBuf {
    let dest = data_root.join(FONTS_DIR);
    let _ = std::fs::create_dir_all(&dest);
    let Some(app_root) = app_root else {
        return dest;
    };
    let src = app_root.join(FONTS_DIR);
    if !src.is_dir() || same_dir(&src, &dest) {
        return dest;
    }
    copy_missing_font_files(&src, &dest);
    dest
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => {
            let left: Vec<_> = a.components().collect();
            let right: Vec<_> = b.components().collect();
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right.iter())
                    .all(|(x, y)| x.as_os_str().eq_ignore_ascii_case(y.as_os_str()))
        }
    }
}

fn copy_missing_font_files(src: &Path, dest: &Path) {
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() || !is_font_ext(&path) {
            continue;
        }
        let Some(name) = path.file_name() else {
            continue;
        };
        let target = dest.join(name);
        if target.is_file() {
            continue;
        }
        let _ = std::fs::copy(&path, &target);
    }
}

fn is_font_ext(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf"))
}

pub fn log_fallback_base() -> Option<PathBuf> {
    data_root().as_ref().ok().map(|root| root.path.clone())
}

pub fn data_root_log_line() -> String {
    match data_root() {
        Ok(root) => format!("{} ({})", root.path.display(), root.source.label()),
        Err(e) => format!("<unresolved: {}>", e.message()),
    }
}

pub fn user_home() -> Option<PathBuf> {
    static HOME: OnceLock<Option<PathBuf>> = OnceLock::new();
    HOME.get_or_init(|| DataEnv::from_process().home.map(PathBuf::from))
        .clone()
}

pub fn redact_home(text: &str) -> String {
    match user_home() {
        Some(home) => redact_prefix(text, &home),
        None => text.to_string(),
    }
}

static DATA_ROOT_OVERRIDE: OnceLock<Result<DataRoot, DataRootError>> = OnceLock::new();

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(local: Option<&str>, xdg: Option<&str>, home: Option<&str>) -> DataEnv {
        DataEnv {
            local_app_data: local.map(OsString::from),
            xdg_data_home: xdg.map(OsString::from),
            home: home.map(OsString::from),
        }
    }

    #[test]
    fn explicit_override_beats_everything() {
        let install = PathBuf::from(r"D:\app");
        let env = env_of(Some(r"C:\Users\u\AppData\Local"), None, None);

        let root = resolve_data_root(
            &install,
            true,
            Some(Path::new(r"D:\data")),
            Platform::Windows,
            &env,
        )
        .unwrap();
        assert_eq!(root.path, PathBuf::from(r"D:\data"));
        assert_eq!(root.source, DataRootSource::Explicit);
    }

    #[test]
    fn writable_install_dir_keeps_data_portable() {
        let install = PathBuf::from(r"D:\OneAsr");
        let env = env_of(Some(r"C:\Users\u\AppData\Local"), None, None);
        let root = resolve_data_root(&install, true, None, Platform::Windows, &env).unwrap();
        assert_eq!(root.path, install);
        assert_eq!(root.source, DataRootSource::Portable);
    }

    #[test]
    fn read_only_install_dir_falls_back_to_user_data() {
        let install = PathBuf::from("/opt/OneAsr");
        let env = env_of(None, None, Some("/home/u"));
        let root = resolve_data_root(&install, false, None, Platform::Xdg, &env).unwrap();
        assert_eq!(root.path, PathBuf::from("/home/u/.local/share/oneasr"));
        assert_eq!(root.source, DataRootSource::UserData);
    }

    #[test]
    fn user_data_rules_per_platform() {
        let win = env_of(
            Some(r"C:\Users\u\AppData\Local"),
            Some("/xdg"),
            Some("/home/u"),
        );
        assert_eq!(
            user_data_base(Platform::Windows, &win).unwrap(),
            PathBuf::from(r"C:\Users\u\AppData\Local").join("OneAsr")
        );
        let mac = env_of(None, None, Some("/Users/u"));
        assert_eq!(
            user_data_base(Platform::MacOs, &mac).unwrap(),
            PathBuf::from("/Users/u")
                .join("Library")
                .join("Application Support")
                .join("OneAsr")
        );

        let xdg = env_of(None, Some("/xdg/data"), Some("/home/u"));
        assert_eq!(
            user_data_base(Platform::Xdg, &xdg).unwrap(),
            PathBuf::from("/xdg/data/oneasr")
        );

        let plain = env_of(None, None, Some("/home/u"));
        assert_eq!(
            user_data_base(Platform::Xdg, &plain).unwrap(),
            PathBuf::from("/home/u/.local/share/oneasr")
        );

        let empty = env_of(Some(""), Some(""), Some("/home/u"));
        assert_eq!(
            user_data_base(Platform::Windows, &empty),
            None,
            "empty %LOCALAPPDATA% must not become a relative path"
        );
        assert_eq!(
            user_data_base(Platform::Xdg, &empty).unwrap(),
            PathBuf::from("/home/u/.local/share/oneasr")
        );
    }

    #[test]
    fn missing_user_base_is_a_clear_error() {
        let env = DataEnv::default();
        let err = resolve_data_root(Path::new("/opt/OneAsr"), false, None, Platform::Xdg, &env)
            .unwrap_err();
        assert!(
            err.message().contains("$XDG_DATA_HOME"),
            "error must name the missing base: {err}"
        );
        let win_err = resolve_data_root(Path::new(r"C:\app"), false, None, Platform::Windows, &env)
            .unwrap_err();
        assert!(win_err.message().contains("%LOCALAPPDATA%"), "{win_err}");

        for dir in [MODELS_DIR, OUTPUT_DIR, RUNS_DIR] {
            let name = format!("{dir}/");
            assert!(
                err.message().contains(&name),
                "error must list {name}: {err}"
            );
        }
    }

    #[test]
    fn model_dir_prefers_data_then_install() {
        let data = PathBuf::from(r"D:\data");
        let install = PathBuf::from(r"/opt/OneAsr");

        assert_eq!(
            choose_model_dir(&data, &install, DataRootSource::UserData, "m", true, true),
            data.join("models").join("m")
        );

        assert_eq!(
            choose_model_dir(&data, &install, DataRootSource::UserData, "m", false, true),
            install.join("models").join("m")
        );

        assert_eq!(
            choose_model_dir(&data, &install, DataRootSource::UserData, "m", false, false),
            data.join("models").join("m")
        );

        assert_eq!(
            choose_model_dir(&data, &install, DataRootSource::Explicit, "m", false, true),
            data.join("models").join("m")
        );
    }

    #[test]
    fn redaction_hides_the_home_prefix() {
        let home = Path::new(r"C:\Users\someone");
        let line = r"media: C:\Users\someone\Videos\a.mp4 (log C:/Users/someone/x.log)";
        let out = redact_prefix(line, home);
        assert!(!out.contains("someone"), "{out}");
        assert!(out.contains(r"~\Videos\a.mp4"), "{out}");
        assert!(out.contains("~/x.log"), "{out}");
    }

    #[test]
    fn media_stem_from_video_name() {
        assert_eq!(
            media_stem(&Path::new("clips").join("my_video.mp4")),
            "my_video"
        );
        assert_eq!(media_stem(Path::new("demo.wav")), "demo");
    }

    #[test]
    fn output_srt_under_chosen_dir() {
        let dir = Path::new("OneAsr").join("output");
        let p = output_srt_path(&dir, "my_video");
        assert_eq!(p, dir.join("my_video.srt"));
        assert_eq!(
            output_path(&dir, "my_video", "txt"),
            dir.join("my_video.txt")
        );
    }

    #[test]
    fn empty_stem_falls_back() {
        let dir = PathBuf::from("/app/output");
        assert_eq!(
            output_srt_path(&dir, ""),
            PathBuf::from("/app/output/out.srt")
        );
    }

    #[test]
    fn output_dir_is_root_output() {
        let root = Path::new("OneAsr");
        assert_eq!(output_dir_under(root), root.join("output"));
    }

    #[test]
    fn a_scoped_data_root_hides_the_process_level_one() {
        let scope = std::env::temp_dir().join("oneasr-paths-scope");
        set_scoped_data_root(Some(scope.clone()));
        assert_eq!(data_dir(), scope, "作用域优先于进程级数据根");
        assert_eq!(settings_path(), scope.join(SETTINGS_FILE));
        assert_eq!(settings_file(), Some(scope.join(SETTINGS_FILE)));

        set_scoped_data_root(None);
        assert_ne!(data_dir(), scope, "清掉作用域后要回到进程级数据根");
    }

    #[test]
    fn two_scopes_never_see_each_others_settings() {
        let base = std::env::temp_dir().join("oneasr-paths-scope-isolation");
        let _ = std::fs::remove_dir_all(&base);
        let one = base.join("one");
        let two = base.join("two");
        std::fs::create_dir_all(&one).unwrap();
        std::fs::create_dir_all(&two).unwrap();
        std::fs::write(
            one.join(SETTINGS_FILE),
            b"{\"asr_model\":\"fluid-speech-pro\"}",
        )
        .unwrap();

        set_scoped_data_root(Some(one.clone()));
        assert_eq!(data_dir(), one);
        assert!(one.join(SETTINGS_FILE).exists());

        set_scoped_data_root(Some(two.clone()));
        assert_eq!(data_dir(), two);
        assert!(
            !two.join(SETTINGS_FILE).exists(),
            "另一个作用域的设置不该渗进来"
        );

        set_scoped_data_root(None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn run_with_scoped_data_root_restores_the_previous_scope() {
        let base = std::env::temp_dir().join("oneasr-paths-scope-restore");
        let outer = base.join("outer");
        let inner = base.join("inner");
        set_scoped_data_root(Some(outer.clone()));
        let seen = run_with_scoped_data_root(Some(inner.clone()), data_dir);
        assert_eq!(seen, inner, "闭包内 data_dir 必须走新作用域");
        assert_eq!(
            scoped_data_root(),
            Some(outer),
            "跑完必须还回原来的作用域（线程池线程不许被污染）"
        );
        let seen_none = run_with_scoped_data_root(None, scoped_data_root);
        assert_eq!(seen_none, None, "None 作用域 = 回落进程级");
        assert!(scoped_data_root().is_some() && scoped_data_root() != Some(inner));
        set_scoped_data_root(None);
    }

    #[test]
    fn a_scoped_root_never_reads_the_install_settings() {
        let scope = std::env::temp_dir().join("oneasr-paths-scope-install");
        set_scoped_data_root(Some(scope.clone()));
        let install = install_settings_path();
        assert!(
            install.starts_with(&scope),
            "作用域内不得去读安装目录的旧设置：{install:?}"
        );
        assert_ne!(
            install,
            crate::model::resolve_app_root_dir().join(SETTINGS_FILE),
            "作用域内不得指向安装目录"
        );
        set_scoped_data_root(None);
    }

    #[test]
    fn fonts_dir_follows_the_scoped_data_root() {
        let base = std::env::temp_dir().join(format!("oneasr-fonts-scope-{}", std::process::id()));
        set_scoped_data_root(Some(base.clone()));
        assert_eq!(fonts_dir(), base.join(FONTS_DIR));
        set_scoped_data_root(None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ensure_fonts_dir_same_root_does_not_rewrite_itself() {
        let root = std::env::temp_dir().join(format!("oneasr-fonts-same-{}", std::process::id()));
        let fonts = root.join(FONTS_DIR);
        std::fs::create_dir_all(&fonts).unwrap();
        std::fs::write(fonts.join("Keep.ttf"), b"keep").unwrap();
        let out = resolve_fonts_dir(Some(&root), &root);
        assert_eq!(out, fonts);
        assert_eq!(std::fs::read(fonts.join("Keep.ttf")).unwrap(), b"keep");
        let fonts_present = std::fs::read_dir(&fonts)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| is_font_ext(&entry.path()))
            .count();
        assert_eq!(fonts_present, 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ensure_fonts_dir_split_root_copies_only_missing_fonts() {
        let base = std::env::temp_dir().join(format!("oneasr-fonts-split-{}", std::process::id()));
        let app = base.join("app");
        let data = base.join("data");
        std::fs::create_dir_all(app.join(FONTS_DIR)).unwrap();
        std::fs::create_dir_all(data.join(FONTS_DIR)).unwrap();
        std::fs::write(app.join(FONTS_DIR).join("Only.ttf"), b"only").unwrap();
        std::fs::write(app.join(FONTS_DIR).join("Bundled.otf"), b"bundled").unwrap();
        std::fs::write(app.join(FONTS_DIR).join("UPPER.TTF"), b"upper").unwrap();
        std::fs::write(app.join(FONTS_DIR).join("note.txt"), b"note").unwrap();
        std::fs::write(data.join(FONTS_DIR).join("Bundled.otf"), b"user").unwrap();
        std::fs::write(data.join(FONTS_DIR).join("Custom.ttf"), b"custom").unwrap();

        let out = ensure_fonts_dir(Some(&app), &data);
        assert_eq!(out, data.join(FONTS_DIR));
        assert_eq!(std::fs::read(out.join("Only.ttf")).unwrap(), b"only");
        assert_eq!(std::fs::read(out.join("UPPER.TTF")).unwrap(), b"upper");
        assert_eq!(
            std::fs::read(out.join("Bundled.otf")).unwrap(),
            b"user",
            "数据目录里已有的同名字体不能被安装包覆盖"
        );
        assert_eq!(std::fs::read(out.join("Custom.ttf")).unwrap(), b"custom");
        assert!(!out.join("note.txt").exists(), "非字体文件不进 fontsdir");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ensure_fonts_dir_without_app_root_creates_the_data_dir() {
        let data = std::env::temp_dir().join(format!("oneasr-fonts-none-{}", std::process::id()));
        let out = resolve_fonts_dir(None, &data);
        assert_eq!(out, data.join(FONTS_DIR));
        assert!(out.is_dir());
        let _ = std::fs::remove_dir_all(&data);
    }
}
