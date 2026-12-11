//! New ViceLarp builds on GitHub: the newest release of the public releases
//! repository ([`REPO`]: only the zips and their notes; the source stays
//! private). Its `build.txt` is read first, so nothing is downloaded unless
//! the build is newer than this one; then its zip comes down into
//! `updates\` in the Larp folder, checked by size and against the release's
//! `SHA256SUMS.txt` before it is kept. From there the installer takes it like
//! any zip it finds, checking every file against the zip's own manifest.
//!
//! The web requests go through Windows PowerShell, as the launcher's other
//! downloads do (`crate::ready::powershell`); what it prints is read here,
//! so the reading is tested off Windows.

use std::path::{Path, PathBuf};

use super::{Build, MAX_ZIP, zip_name};

/// The public repository the releases are in.
pub const REPO: &str = "XcCVc/ViceLarp-releases";

/// The folder in the Larp folder the downloads go to (the installer looks
/// there too).
pub const FOLDER: &str = "updates";

/// How long a check is good for: the launcher looks again at a start after.
pub const CHECK_EVERY_SECS: u64 = 6 * 3600;

/// When the launcher looks (`Settings::github_updates`).
pub const MODES: &[crate::config::Choice] = &[
    ("download", "Check and download new builds"),
    ("check", "Check, and ask before downloading"),
    ("off", "Off: only zips I download"),
];

/// A file of the release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub size: u64,
    pub url: String,
}

/// The newest release, as far as the launcher needs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    /// The release's page.
    pub page: String,
    pub build: Build,
    pub zip: Asset,
    /// The zip's SHA-256 from `SHA256SUMS.txt`, lowercase.
    pub sha256: String,
}

impl Release {
    /// Where its zip goes in the Larp folder `root`.
    pub fn path(&self, root: &Path) -> PathBuf {
        root.join(FOLDER).join(&self.zip.name)
    }

    /// The zip's size, in MB with one digit.
    pub fn megabytes(&self) -> String {
        format!("{:.1} MB", self.zip.size as f64 / 1_048_576.0)
    }
}

/// Whether `url` is a download from the releases repository (nothing else
/// is fetched).
pub fn from_repo(url: &str) -> bool {
    url.strip_prefix("https://github.com/")
        .and_then(|rest| rest.strip_prefix(REPO))
        .and_then(|rest| rest.strip_prefix("/releases/download/"))
        .is_some_and(|rest| !rest.contains("..") && !rest.contains('?') && !rest.contains('#'))
}

/// A zip's name safe to write as a file: a ViceLarp zip's, with no folder.
pub fn safe_zip(name: &str) -> bool {
    zip_name(name) && !name.contains(['/', '\\', ':']) && !name.contains("..") && name.len() < 128
}

/// The SHA-256 `sums` (`sha256sum`'s lines) gives for `name`.
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.trim().split_once(char::is_whitespace)?;
        let file = file.trim().trim_start_matches('*');
        let leaf = file.rsplit(['/', '\\']).next()?;
        (leaf == name && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// The release from what [`CHECK_PS1`] printed: `tag=`, `page=`, an
/// `asset=` line for each file (size, name and link, by tabs), then the
/// release's `build.txt` and `SHA256SUMS.txt` with each line marked
/// `build:` or `sums:`. Errors say why in the player's words.
pub fn parse_check(out: &str) -> Result<Release, String> {
    let (mut tag, mut page) = (None, None);
    let mut assets = Vec::new();
    let (mut build, mut sums) = (String::new(), String::new());
    for line in out.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(v) = line.strip_prefix("tag=") {
            tag = Some(v.trim().to_owned());
        } else if let Some(v) = line.strip_prefix("page=") {
            page = Some(v.trim().to_owned());
        } else if let Some(v) = line.strip_prefix("asset=") {
            let mut parts = v.split('\t');
            if let (Some(size), Some(name), Some(url)) = (parts.next(), parts.next(), parts.next()) {
                assets.push(Asset {
                    name: name.trim().to_owned(),
                    size: size.trim().parse().unwrap_or(0),
                    url: url.trim().to_owned(),
                });
            }
        } else if let Some(v) = line.strip_prefix("build:") {
            build.push_str(v);
            build.push('\n');
        } else if let Some(v) = line.strip_prefix("sums:") {
            sums.push_str(v);
            sums.push('\n');
        } else if let Some(v) = line.strip_prefix("error=") {
            return Err(v.trim().to_owned());
        }
    }
    let Some(tag) = tag.filter(|t| !t.is_empty()) else {
        // Not the script's answer: PowerShell did not run, or failed first.
        let last = out.lines().map(str::trim).rfind(|l| !l.is_empty());
        return Err(match last {
            None => "PowerShell did not answer".to_owned(),
            Some(l) => format!("PowerShell said: {}", l.chars().take(160).collect::<String>()),
        });
    };
    let build = Build::parse(&build).map_err(|e| format!("the release {tag} is not usable: {e}"))?;
    let zip = assets
        .iter()
        .find(|a| a.name.to_ascii_lowercase().ends_with(".zip"))
        .cloned()
        .ok_or_else(|| format!("the release {tag} has no zip"))?;
    if !safe_zip(&zip.name) || !from_repo(&zip.url) {
        return Err(format!("the release {tag}'s zip is not a ViceLarp zip from {REPO}"));
    }
    if zip.size == 0 || zip.size >= MAX_ZIP {
        return Err(format!("the release {tag}'s zip has no usable size"));
    }
    let sha256 = sum_for(&sums, &zip.name).ok_or_else(|| format!("the release {tag} lists no SHA-256 for its zip"))?;
    Ok(Release {
        tag,
        page: page.unwrap_or_else(|| format!("https://github.com/{REPO}/releases")),
        build,
        zip,
        sha256,
    })
}

/// Reads the newest release: its list, `build.txt` and `SHA256SUMS.txt`.
const CHECK_PS1: &str = r#"param([Parameter(Mandatory=$true)][string]$Repo)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
$headers = @{ 'Accept' = 'application/vnd.github+json'; 'User-Agent' = 'ViceLarp-launcher' }
function Get-Text([string]$url) {
    $tmp = [IO.Path]::GetTempFileName()
    try {
        if (Get-Command curl.exe -ErrorAction SilentlyContinue) {
            & curl.exe --location --fail --silent --show-error --max-time 60 --user-agent ViceLarp-launcher --output $tmp $url
            if ($LASTEXITCODE -ne 0) { throw "curl exit $LASTEXITCODE" }
        } else {
            Invoke-WebRequest -Uri $url -OutFile $tmp -UseBasicParsing -Headers $headers -TimeoutSec 60
        }
        return [IO.File]::ReadAllText($tmp)
    } finally { Remove-Item -LiteralPath $tmp -ErrorAction SilentlyContinue }
}
try {
    $r = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers $headers -UseBasicParsing -TimeoutSec 30
} catch {
    $code = $null
    try { $code = [int]$_.Exception.Response.StatusCode } catch {}
    if ($code -eq 404) { "error=GitHub has no ViceLarp release yet"; exit 0 }
    "error=GitHub did not answer: $($_.Exception.Message)"; exit 0
}
"tag=$($r.tag_name)"
"page=$($r.html_url)"
foreach ($a in $r.assets) { "asset=$($a.size)`t$($a.name)`t$($a.browser_download_url)" }
foreach ($want in @('build.txt', 'SHA256SUMS.txt')) {
    $a = $r.assets | Where-Object { $_.name -eq $want } | Select-Object -First 1
    if (-not $a -or $a.size -gt 1048576) { continue }
    $mark = if ($want -eq 'build.txt') { 'build:' } else { 'sums:' }
    try { (Get-Text $a.browser_download_url) -split "`r?`n" | ForEach-Object { "$mark$_" } }
    catch { "error=GitHub did not give $($want): $($_.Exception.Message)"; exit 0 }
}
"#;

/// Downloads the zip to `-Out`, through a `.part` file checked by size and
/// SHA-256 before it takes the name. Nothing unchecked is kept.
const DOWNLOAD_PS1: &str = r#"param(
    [Parameter(Mandatory=$true)][string]$Url,
    [Parameter(Mandatory=$true)][string]$Out,
    [Parameter(Mandatory=$true)][long]$Size,
    [Parameter(Mandatory=$true)][string]$Sha
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
$part = "$Out.part"
try {
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $Out) | Out-Null
    if (Get-Command curl.exe -ErrorAction SilentlyContinue) {
        & curl.exe --location --fail --silent --show-error --user-agent ViceLarp-launcher --output $part $Url
        if ($LASTEXITCODE -ne 0) { throw "the download stopped (curl exit $LASTEXITCODE)" }
    } else {
        Invoke-WebRequest -Uri $Url -OutFile $part -UseBasicParsing -Headers @{ 'User-Agent' = 'ViceLarp-launcher' }
    }
    $got = (Get-Item -LiteralPath $part).Length
    if ($got -ne $Size) { throw "it is $got bytes, not the release's $Size" }
    $hash = (Get-FileHash -LiteralPath $part -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($hash -ne $Sha.ToLowerInvariant()) { throw "its SHA-256 is not the release's" }
    Move-Item -LiteralPath $part -Destination $Out -Force
    "ok=$Out"
} catch {
    Remove-Item -LiteralPath $part -ErrorAction SilentlyContinue
    "error=$($_.Exception.Message)"
}
"#;

/// Reads the newest release (on a thread: it waits on the network).
pub fn check() -> Result<Release, String> {
    #[cfg(not(windows))]
    if std::env::var_os("LARPCITY_PREVIEW_GITHUB").is_some() {
        return parse_check(&preview_answer());
    }
    let (_, out) = crate::ready::powershell("github-check", CHECK_PS1, &["-Repo".into(), REPO.into()]);
    parse_check(&out)
}

/// The preview's stand-in for GitHub (`LARPCITY_PREVIEW_GITHUB`): a release
/// made now, so it is newer than any build.
#[cfg(not(windows))]
fn preview_answer() -> String {
    let at = format!("https://github.com/{REPO}/releases/download/vicelarp-0a1b2c3d");
    format!(
        "tag=vicelarp-0a1b2c3d\npage=https://github.com/{REPO}/releases/tag/vicelarp-0a1b2c3d\n\
         asset=28468946\tViceLarp-0a1b2c3d.zip\t{at}/ViceLarp-0a1b2c3d.zip\n\
         build:product=ViceLarp\nbuild:version=2.0.0-amd\nbuild:commit=0a1b2c3d{}\nbuild:time={}\n\
         sums:{}  ViceLarp-0a1b2c3d.zip\n",
        "0".repeat(32),
        crate::fmt::now(),
        "0".repeat(64)
    )
}

/// Downloads `release`'s zip into `updates\` under `root` (on a thread);
/// the zip's path once it is there and checked.
pub fn download(release: &Release, root: &Path) -> Result<PathBuf, String> {
    // Checked again here: the release came from the network.
    if !safe_zip(&release.zip.name) || !from_repo(&release.zip.url) {
        return Err("the release's zip is not a ViceLarp zip from the releases repository".into());
    }
    let out = release.path(root);
    let args: Vec<std::ffi::OsString> = vec![
        "-Url".into(),
        release.zip.url.clone().into(),
        "-Out".into(),
        out.clone().into(),
        "-Size".into(),
        release.zip.size.to_string().into(),
        "-Sha".into(),
        release.sha256.clone().into(),
    ];
    let (_, text) = crate::ready::powershell("github-zip", DOWNLOAD_PS1, &args);
    download_result(&text, &out)
}

fn download_result(text: &str, out: &Path) -> Result<PathBuf, String> {
    for line in text.lines() {
        if let Some(why) = line.strip_prefix("error=") {
            return Err(why.trim().to_owned());
        }
        if line.starts_with("ok=") {
            return Ok(out.to_owned());
        }
    }
    Err(match text.trim() {
        "" => "PowerShell did not run".to_owned(),
        other => other.lines().last().unwrap_or(other).to_owned(),
    })
}

/// How far a download is: the bytes in its `.part` file so far.
pub fn downloaded(release: &Release, root: &Path) -> u64 {
    let mut part = release.path(root).into_os_string();
    part.push(".part");
    std::fs::metadata(PathBuf::from(part)).map_or(0, |m| m.len())
}

/// Whether a check is due: never checked, or longer ago than
/// [`CHECK_EVERY_SECS`] (a clock set back counts as due).
pub fn due(last: u64, now: u64) -> bool {
    last == 0 || now < last || now - last >= CHECK_EVERY_SECS
}

/// How many of the zips in `updates\` are kept: the newest, and one before
/// it to go back to.
const KEEP: usize = 2;

/// The zips in `updates\` to remove: past the newest [`KEEP`], and older
/// than the `running` build (each holds a whole build). None for a local
/// build, and nothing anywhere else.
pub fn old_downloads(found: &[super::Candidate], root: &Path, running: Option<&super::Stamp>) -> Vec<PathBuf> {
    if running.is_none() {
        return Vec::new();
    }
    let dir = root.join(FOLDER);
    let mut ours: Vec<&super::Candidate> = found.iter().filter(|c| c.path.parent() == Some(dir.as_path())).collect();
    ours.sort_by_key(|c| std::cmp::Reverse(c.time));
    ours.into_iter()
        .skip(KEEP)
        .filter(|c| c.relation(running) == super::Relation::Older)
        .map(|c| c.path.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "e729af8bb1d4569a3758aaf425a231980886b4be";
    const ZIP_SHA: &str = "9fad27f4e08acd9b283873965d704b70501a2a0c1e0970ce036a6ed98d066b4f";

    fn printed() -> String {
        format!(
            "tag=vicelarp-e729af8b\r\npage=https://github.com/{REPO}/releases/tag/vicelarp-e729af8b\r\n\
             asset=99\tbuild.txt\thttps://github.com/{REPO}/releases/download/vicelarp-e729af8b/build.txt\r\n\
             asset=28468946\tViceLarp-e729af8b.zip\thttps://github.com/{REPO}/releases/download/vicelarp-e729af8b/ViceLarp-e729af8b.zip\r\n\
             asset=180\tSHA256SUMS.txt\thttps://github.com/{REPO}/releases/download/vicelarp-e729af8b/SHA256SUMS.txt\r\n\
             build:product=ViceLarp\r\nbuild:version=2.0.0-amd\r\nbuild:commit={SHA}\r\nbuild:time=1797000000\r\nbuild:\r\n\
             sums:{}  ViceLarp-e729af8b.zip\r\nsums:{}  build.txt\r\n",
            ZIP_SHA.to_ascii_uppercase(),
            "a".repeat(64)
        )
    }

    #[test]
    fn a_release_is_read_from_what_powershell_printed() {
        let r = parse_check(&printed()).unwrap();
        assert_eq!(r.tag, "vicelarp-e729af8b");
        assert_eq!(r.build.commit, SHA);
        assert_eq!(r.build.time, 1797000000);
        assert_eq!(r.zip.name, "ViceLarp-e729af8b.zip");
        assert_eq!(r.zip.size, 28468946);
        assert_eq!(r.sha256, ZIP_SHA);
        assert_eq!(r.megabytes(), "27.2 MB");
        assert_eq!(r.path(Path::new("C:/Larp")), Path::new("C:/Larp").join("updates").join("ViceLarp-e729af8b.zip"));
    }

    #[test]
    fn a_release_that_is_not_whole_or_not_ours_is_refused() {
        assert_eq!(parse_check("error=GitHub has no ViceLarp release yet").unwrap_err(), "GitHub has no ViceLarp release yet");
        assert_eq!(parse_check("").unwrap_err(), "PowerShell did not answer");
        assert_eq!(parse_check("oops\r\n\r\n").unwrap_err(), "PowerShell said: oops");
        let no_sum = printed().replace(&ZIP_SHA.to_ascii_uppercase(), "nothex");
        assert!(parse_check(&no_sum).unwrap_err().contains("SHA-256"));
        let elsewhere = printed().replace(
            &format!("https://github.com/{REPO}/releases/download/vicelarp-e729af8b/ViceLarp-e729af8b.zip"),
            "https://example.com/ViceLarp-e729af8b.zip",
        );
        assert!(parse_check(&elsewhere).unwrap_err().contains("not a ViceLarp zip"));
        let other_product = printed().replace("build:product=ViceLarp", "build:product=Other");
        assert!(parse_check(&other_product).is_err());
        let huge = printed().replace("asset=28468946", &format!("asset={}", MAX_ZIP));
        assert!(parse_check(&huge).is_err());
    }

    #[test]
    fn only_the_repositorys_downloads_and_plain_zip_names_pass() {
        assert!(from_repo(&format!("https://github.com/{REPO}/releases/download/t/ViceLarp-1.zip")));
        assert!(!from_repo(&format!("http://github.com/{REPO}/releases/download/t/ViceLarp-1.zip")));
        assert!(!from_repo("https://github.com/someone/else/releases/download/t/ViceLarp-1.zip"));
        assert!(!from_repo(&format!("https://github.com/{REPO}/releases/download/../x.zip")));
        assert!(!from_repo(&format!("https://github.com/{REPO}-evil/releases/download/t/x.zip")));
        assert!(safe_zip("ViceLarp-e729af8b.zip"));
        assert!(!safe_zip("..\\ViceLarp.zip"));
        assert!(!safe_zip("ViceLarp/../x.zip"));
        assert!(!safe_zip("other.zip"));
    }

    #[test]
    fn sums_are_found_by_file_name_in_either_form() {
        let h = "B".repeat(64);
        assert_eq!(sum_for(&format!("{h} *ViceLarp-1.zip\n"), "ViceLarp-1.zip"), Some("b".repeat(64)));
        assert_eq!(sum_for(&format!("{h}  dist/ViceLarp-1.zip"), "ViceLarp-1.zip"), Some("b".repeat(64)));
        assert_eq!(sum_for(&format!("{h}  ViceLarp-2.zip"), "ViceLarp-1.zip"), None);
    }

    #[test]
    fn a_download_says_where_it_went_or_why_not() {
        let out = Path::new("C:/Larp/updates/ViceLarp-1.zip");
        assert_eq!(download_result("ok=C:/Larp/updates/ViceLarp-1.zip\r\n", out), Ok(out.to_owned()));
        assert_eq!(download_result("error=its SHA-256 is not the release's", out).unwrap_err(), "its SHA-256 is not the release's");
        assert!(download_result("", out).is_err());
    }

    fn zip_at(path: PathBuf, time: u64) -> super::super::Candidate {
        super::super::Candidate {
            path,
            version: String::new(),
            commit: format!("{time:040x}"),
            time,
            whats_new: None,
        }
    }

    #[test]
    fn only_old_github_zips_past_the_newest_two_go() {
        let root = Path::new("C:/Larp");
        let ours = root.join(FOLDER);
        let found = vec![
            zip_at(ours.join("ViceLarp-5.zip"), 500),
            zip_at(ours.join("ViceLarp-4.zip"), 400),
            zip_at(ours.join("ViceLarp-3.zip"), 300),
            zip_at(ours.join("ViceLarp-2.zip"), 200),
            zip_at(Path::new("C:/Users/me/Downloads/ViceLarp-1.zip").to_owned(), 100),
        ];
        let stamp = |time: u64| super::super::Stamp { commit: format!("{time:040x}"), time };
        assert_eq!(
            old_downloads(&found, root, Some(&stamp(350))),
            vec![ours.join("ViceLarp-3.zip"), ours.join("ViceLarp-2.zip")],
            "past the newest two, older than this build; Downloads is not ours"
        );
        assert_eq!(
            old_downloads(&found, root, Some(&stamp(250))),
            vec![ours.join("ViceLarp-2.zip")],
            "a zip newer than this build stays"
        );
        assert!(old_downloads(&found, root, None).is_empty(), "a local build removes nothing");
    }

    #[test]
    fn a_check_is_due_every_six_hours() {
        assert!(due(0, 100));
        assert!(!due(1000, 1000 + CHECK_EVERY_SECS - 1));
        assert!(due(1000, 1000 + CHECK_EVERY_SECS));
        assert!(due(5000, 4000), "a clock set back");
    }
}
