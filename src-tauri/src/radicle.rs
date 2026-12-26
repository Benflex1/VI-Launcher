//! Signed sources from Radicle over HTTPS, without a Radicle client.
//!
//! A Radicle project's ID is the git hash of its first identity document, and
//! that document names the keys of its maintainers. Each maintainer signs the
//! list of refs they publish. So the ID alone says whose signature counts, and
//! any server may hand out the data: this module checks
//!
//! 1. the identity document against the project's ID,
//! 2. the signature over the list of refs with the key that document names,
//! 3. that the signed list belongs to this project, because one key can sign
//!    several, and
//! 4. in [`fetch`], the commit received against the one in that list.

use crate::cancel::CancelToken;
use crate::runtime_build::{git, git_quiet, run, tail};
use crate::runtime_install::curl;
use crate::tools::Tools;
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use serde_json::Value;
use std::path::Path;
use std::process::Stdio;

/// Public servers that hand out Radicle projects over HTTPS.
pub const SEEDS: [&str; 3] = [
    "https://iris.radicle.network",
    "https://seed.radicle.garden",
    "https://seed.pipapo.org",
];
/// The start of a public key's text form that says it is an Ed25519 key.
const ED25519: [u8; 2] = [0xed, 0x01];

/// The newest commit a maintainer signed for the project's main branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    /// The repository it was read from.
    address: String,
    /// The ref that holds it there.
    reference: String,
    pub commit: String,
}

fn base58(text: &str) -> Option<Vec<u8>> {
    const DIGITS: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    if text.len() > 64 {
        return None;
    }
    let mut bytes: Vec<u8> = vec![];
    for digit in text.bytes() {
        let mut carry = DIGITS.iter().position(|known| *known == digit)? as u32;
        for byte in bytes.iter_mut().rev() {
            carry += u32::from(*byte) * 58;
            *byte = carry as u8;
            carry >>= 8;
        }
        while carry > 0 {
            bytes.insert(0, carry as u8);
            carry >>= 8;
        }
    }
    let zeros = text.bytes().take_while(|digit| *digit == b'1').count();
    bytes.splice(0..0, std::iter::repeat_n(0, zeros));
    Some(bytes)
}

/// The git hash a project ID stands for.
fn identity(project: &str) -> Option<String> {
    let bytes = base58(project.strip_prefix('z')?)?;
    (bytes.len() == 20).then(|| bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

pub fn is_project(id: &str) -> bool {
    identity(id).is_some()
}

pub fn is_commit(text: &str) -> bool {
    text.len() == 40
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The maintainer whose signature counts, and the project's main branch.
struct Maintainer {
    /// The key as it names the maintainer's refs.
    name: String,
    key: VerifyingKey,
    branch: String,
}

fn maintainer(document: &[u8]) -> Result<Maintainer, String> {
    let unusable = || "The project's identity document cannot be read.".to_owned();
    let document: Value = serde_json::from_slice(document).map_err(|_| unusable())?;
    if document["threshold"].as_u64() != Some(1) {
        return Err(
            "The project needs the signatures of several maintainers, which Pierhead cannot check."
                .into(),
        );
    }
    let name = document["delegates"][0]
        .as_str()
        .and_then(|key| key.strip_prefix("did:key:"))
        .ok_or_else(unusable)?;
    let key = name
        .strip_prefix('z')
        .and_then(base58)
        .and_then(|bytes| <[u8; 32]>::try_from(bytes.strip_prefix(&ED25519)?).ok())
        .and_then(|bytes| VerifyingKey::from_bytes(&bytes).ok())
        .ok_or_else(unusable)?;
    let branch = document["payload"]["xyz.radicle.project"]["defaultBranch"]
        .as_str()
        .filter(|branch| crate::runtime_list::safe_name(branch) && !branch.starts_with('-'))
        .ok_or_else(unusable)?;
    Ok(Maintainer {
        name: name.to_owned(),
        key,
        branch: branch.to_owned(),
    })
}

/// The commit of `name` in a signed list of refs: lines of `<commit> <ref>`.
fn listed<'a>(refs: &'a str, name: &str) -> Option<&'a str> {
    refs.lines()
        .filter_map(|line| line.split_once(' '))
        .find(|(commit, found)| *found == name && is_commit(commit))
        .map(|(commit, _)| commit)
}

fn blob(tools: &Tools, repo: &Path, name: &str) -> Result<Vec<u8>, String> {
    let output = git(tools, repo)?
        .args(["cat-file", "blob", name])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("git could not start: {error}"))?;
    if !output.status.success() {
        return Err("the server's answer is incomplete".into());
    }
    Ok(output.stdout)
}

/// Fetches refs into `repo`. Every received object is checked, and nothing but
/// the fetch itself runs. Lines of git's progress go to `on_line`.
fn get(
    tools: &Tools,
    repo: &Path,
    address: &str,
    refs: &[&str],
    options: &[&str],
    cancel: &CancelToken,
    on_line: impl FnMut(&str),
) -> Result<(), String> {
    let mut command = git(tools, repo)?;
    if address.starts_with("https://") {
        // Also applies to an address the server redirects to.
        command.args([
            "-c",
            "protocol.allow=never",
            "-c",
            "protocol.https.allow=always",
        ]);
    }
    command
        .args(["-c", "credential.helper="])
        .args(["-c", "fetch.fsckObjects=true"])
        .args(["-c", "http.lowSpeedLimit=512", "-c", "http.lowSpeedTime=20"])
        .args(["fetch", "--no-tags", "--no-write-fetch-head"])
        .args(["--no-recurse-submodules", "--no-auto-maintenance"])
        .args(options)
        .arg(address)
        .args(refs);
    let log = tempfile::NamedTempFile::new().map_err(|error| error.to_string())?;
    if run(command, log.path(), cancel, on_line)?.success() {
        return Ok(());
    }
    Err(tail(log.path(), 2))
}

/// The newest commit the maintainer of `project` signed, from the first of
/// `seeds` that answers with a valid signature. `scratch` is an existing folder
/// for the short time this takes.
pub fn signed_branch(
    tools: &Tools,
    project: &str,
    seeds: &[&str],
    scratch: &Path,
    cancel: &CancelToken,
) -> Result<Signed, String> {
    let identity = identity(project).ok_or("This is not the ID of a Radicle project.")?;
    // The first server is the one that usually has it, so its answer says most.
    let mut problem = None;
    for seed in seeds {
        let address = format!("{seed}/{project}.git");
        match signed_at(tools, &identity, &address, scratch, cancel) {
            Ok(signed) => return Ok(signed),
            Err(error) => {
                cancel.check()?;
                problem.get_or_insert(format!("{seed}: {error}"));
            }
        }
    }
    Err(format!(
        "No Radicle server supplied a source signed by the project's maintainer. Check your connection and try again. {}",
        problem.unwrap_or_default()
    ))
}

fn signed_at(
    tools: &Tools,
    identity: &str,
    address: &str,
    scratch: &Path,
    cancel: &CancelToken,
) -> Result<Signed, String> {
    let folder = tempfile::tempdir_in(scratch).map_err(|error| error.to_string())?;
    let repo = folder.path();
    git_quiet(tools, repo, &["init", "-q", "--bare", "--template="])?;
    let quiet = ["-q"];
    // The whole history of the identity, which is a handful of small commits:
    // the project's ID names the first document.
    let id = "+refs/rad/id:refs/rad/id";
    get(tools, repo, address, &[id], &quiet, cancel, |_| {})?;
    let maintainer = maintainer(&blob(tools, repo, identity)?)?;
    // A later document may have taken the first key away.
    if let Ok(newest) = blob(tools, repo, "refs/rad/id:embeds/radicle.json")
        && !String::from_utf8_lossy(&newest).contains(&maintainer.name)
    {
        return Err(
            "the project changed who may sign it, which this version of Pierhead cannot follow"
                .into(),
        );
    }

    let own = format!("refs/namespaces/{}/refs", maintainer.name);
    let signed = format!("+{own}/rad/sigrefs:refs/signed");
    let newest = ["-q", "--depth=1"];
    get(tools, repo, address, &[&signed], &newest, cancel, |_| {})?;
    let refs = blob(tools, repo, "refs/signed:refs")?;
    let signature = blob(tools, repo, "refs/signed:signature")?;
    Signature::from_slice(&signature)
        .and_then(|signature| maintainer.key.verify_strict(&refs, &signature))
        .map_err(|_| "the signature is not the maintainer's")?;
    let refs = String::from_utf8(refs).map_err(|_| "the signed list cannot be read")?;

    let root = listed(&refs, "refs/rad/root").ok_or("the signed list names no project")?;
    let document = format!("{root}:embeds/radicle.json");
    if git_quiet(tools, repo, &["rev-parse", "--verify", "-q", &document]).as_deref()
        != Ok(identity)
    {
        return Err("the signed list belongs to another project".into());
    }
    let branch = format!("refs/heads/{}", maintainer.branch);
    let commit = listed(&refs, &branch).ok_or("the signed list has no main branch")?;
    Ok(Signed {
        address: address.to_owned(),
        reference: format!("{own}/heads/{}", maintainer.branch),
        commit: commit.to_owned(),
    })
}

/// What a server says about a commit.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Told {
    pub id: String,
    pub summary: String,
    pub description: String,
    pub parents: Vec<String>,
    pub committer: Committer,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Committer {
    pub time: u64,
}

/// The newest commits of the signed branch, the newest first, from the server
/// that supplied it. Nothing here is signed: it is for people to read.
pub fn history(tools: &Tools, signed: &Signed, project: &str) -> Result<Vec<Told>, String> {
    let seed = signed
        .address
        .strip_suffix(&format!("/{project}.git"))
        .ok_or("The server has no address.")?;
    let output = curl(tools, "Reading what is new")?
        .args(["--max-time", "15", "--max-filesize", "1048576"])
        .arg(format!(
            "{seed}/api/v1/repos/rad:{project}/commits?parent={}&perPage=50",
            signed.commit
        ))
        .output()
        .map_err(|error| format!("The HTTPS client could not start: {error}"))?;
    if !output.status.success() {
        return Err("The server did not say what is new.".into());
    }
    serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
}

/// Fetches the signed commit with its history into the repository `repo`,
/// under `name`. What `repo` already has is not downloaded again.
pub fn fetch(
    tools: &Tools,
    signed: &Signed,
    repo: &Path,
    name: &str,
    cancel: &CancelToken,
    on_line: impl FnMut(&str),
) -> Result<(), String> {
    let incoming = "refs/vi-launcher/incoming";
    let refs = format!("+{}:{incoming}", signed.reference);
    get(
        tools,
        repo,
        &signed.address,
        &[&refs],
        &["--progress"],
        cancel,
        on_line,
    )
    .map_err(|error| format!("The source could not be downloaded. Try again. {error}"))?;
    let received = git_quiet(tools, repo, &["rev-parse", "--verify", "-q", incoming]);
    let as_signed = received.as_deref() == Ok(&signed.commit);
    if as_signed {
        git_quiet(tools, repo, &["update-ref", name, &signed.commit])?;
    }
    git_quiet(tools, repo, &["update-ref", "-d", incoming])?;
    if !as_signed {
        return Err(
            "The source changed while it was downloaded, or it is not the signed one. Try again."
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::json;
    use std::fs;
    use std::io::Write;
    use std::path::PathBuf;
    use std::process::Command;

    fn to_base58(bytes: &[u8]) -> String {
        const DIGITS: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
        let mut number = bytes.to_vec();
        let mut text = vec![];
        while number.iter().any(|byte| *byte != 0) {
            let mut rest = 0u32;
            for byte in &mut number {
                rest = rest * 256 + u32::from(*byte);
                *byte = (rest / 58) as u8;
                rest %= 58;
            }
            text.push(DIGITS[rest as usize]);
        }
        let zeros = bytes.iter().take_while(|byte| **byte == 0).count();
        text.extend(std::iter::repeat_n(b'1', zeros));
        text.reverse();
        String::from_utf8(text).unwrap()
    }

    /// A Radicle server with one project of one maintainer.
    pub struct Project {
        pub id: String,
        pub seed: String,
        repo: PathBuf,
        key: SigningKey,
        own: String,
        root: String,
    }

    impl Project {
        /// `name` makes the ID, `key` the maintainer.
        pub fn new(folder: &Path, name: &str, key: u8) -> Self {
            let key = SigningKey::from_bytes(&[key; 32]);
            let public = [&ED25519[..], key.verifying_key().as_bytes()].concat();
            let public = format!("z{}", to_base58(&public));
            let document = json!({
                "delegates": [format!("did:key:{public}")],
                "payload": { "xyz.radicle.project": { "defaultBranch": "main", "name": name } },
                "threshold": 1
            });
            let repo = folder.join("new.git");
            fs::create_dir_all(&repo).unwrap();
            let mut project = Self {
                id: String::new(),
                seed: folder.to_str().unwrap().to_owned(),
                own: format!("refs/namespaces/{public}/refs"),
                repo,
                key,
                root: String::new(),
            };
            project.git(&["init", "-q", "--bare"], b"");
            let blob = project.git(
                &["hash-object", "-w", "--stdin"],
                document.to_string().as_bytes(),
            );
            let embeds = project.tree(&[("100644 blob", &blob, "radicle.json")]);
            let tree = project.tree(&[("040000 tree", &embeds, "embeds")]);
            project.root = project.commit(&tree, None);
            project.point("refs/rad/id", &project.root);
            let hash: Vec<u8> = (0..20)
                .map(|at| u8::from_str_radix(&blob[at * 2..at * 2 + 2], 16).unwrap())
                .collect();
            project.id = format!("z{}", to_base58(&hash));
            let named = folder.join(format!("{}.git", project.id));
            fs::rename(&project.repo, &named).unwrap();
            project.repo = named;
            project
        }

        fn git(&self, args: &[&str], input: &[u8]) -> String {
            let mut child = Command::new("git")
                .arg("-C")
                .arg(&self.repo)
                .args(["-c", "user.name=t", "-c", "user.email=t@example.org"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(input).unwrap();
            let output = child.wait_with_output().unwrap();
            assert!(output.status.success(), "git {args:?}");
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        }

        fn tree(&self, entries: &[(&str, &str, &str)]) -> String {
            let lines: String = entries
                .iter()
                .map(|(kind, id, name)| format!("{kind} {id}\t{name}\n"))
                .collect();
            self.git(&["mktree"], lines.as_bytes())
        }

        fn commit(&self, tree: &str, parent: Option<&str>) -> String {
            let mut args = vec!["commit-tree", tree, "-m", "x"];
            args.extend(parent.iter().flat_map(|parent| ["-p", parent]));
            self.git(&args, b"")
        }

        fn point(&self, name: &str, commit: &str) {
            self.git(&["update-ref", name, commit], b"");
        }

        /// Commits these files to the main branch, without signing it.
        pub fn push(&self, files: &[(&str, &str)]) -> String {
            let work = tempfile::tempdir().unwrap();
            for (path, content) in files {
                let path = work.path().join(path);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(path, content).unwrap();
            }
            let work = format!("--work-tree={}", work.path().display());
            self.git(&[&work, "add", "-A"], b"");
            let tree = self.git(&["write-tree"], b"");
            let main = format!("{}/heads/main", self.own);
            let parent = Command::new("git")
                .arg("-C")
                .arg(&self.repo)
                .args(["rev-parse", "--verify", "-q", &main])
                .output()
                .unwrap();
            let parent = String::from_utf8(parent.stdout).unwrap();
            let commit = self.commit(&tree, Some(parent.trim()).filter(|it| !it.is_empty()));
            self.point(&main, &commit);
            commit
        }

        /// Signs a list that says `commit` is the main branch.
        pub fn sign(&self, commit: &str) {
            let root = &self.root;
            self.publish(
                format!("{commit} refs/heads/main\n{root} refs/rad/id\n{root} refs/rad/root\n")
                    .as_bytes(),
                &self.key,
            );
        }

        fn publish(&self, refs: &[u8], key: &SigningKey) {
            let signature = key.sign(refs).to_bytes();
            let refs = self.git(&["hash-object", "-w", "--stdin"], refs);
            let signature = self.git(&["hash-object", "-w", "--stdin"], &signature);
            let tree = self.tree(&[
                ("100644 blob", &refs, "refs"),
                ("100644 blob", &signature, "signature"),
            ]);
            let commit = self.commit(&tree, None);
            self.point(&format!("{}/rad/sigrefs", self.own), &commit);
        }

        fn read(&self) -> Result<Signed, String> {
            let scratch = tempfile::tempdir().unwrap();
            signed_branch(
                &Tools::default(),
                &self.id,
                &[&self.seed],
                scratch.path(),
                &CancelToken::new(),
            )
        }
    }

    #[test]
    fn a_project_id_is_the_hash_of_its_identity_document() {
        // PengVIn's ID and the hash of its document, as its server gives them.
        assert_eq!(
            identity("z2K8fticzSEZb5PF9YDFk2GHY3V3b").as_deref(),
            Some("5e37fd7c53631a3c7ebe6c0933fb89e1cf7a9b06")
        );
        for wrong in [
            "",
            "z",
            "z2K8",
            "2K8fticzSEZb5PF9YDFk2GHY3V3b",
            "z0OIl",
            "../x",
        ] {
            assert!(!is_project(wrong), "{wrong}");
        }
        assert_eq!(base58("11"), Some(vec![0, 0]));
        let document = br#"{"delegates":["did:key:z6MkkqggdCL9gzKmDcrEYVjT4NW5TbB8E6jmkrnW34sj9oih"],"payload":{"xyz.radicle.project":{"defaultBranch":"main","description":"","name":"PengVIn"}},"threshold":1}"#;
        let maintainer = maintainer(document).unwrap();
        assert_eq!(maintainer.branch, "main");
        // The key PengVIn's own installer carries.
        assert_eq!(maintainer.key.as_bytes()[..4], [0x5e, 0xe4, 0xc2, 0x1a]);
    }

    #[test]
    #[ignore = "asks the public Radicle servers"]
    fn pengvin_is_signed_on_the_public_servers() {
        let scratch = tempfile::tempdir().unwrap();
        let signed = signed_branch(
            &Tools::default(),
            "z2K8fticzSEZb5PF9YDFk2GHY3V3b",
            &SEEDS,
            scratch.path(),
            &CancelToken::new(),
        );
        println!("{signed:?}");
        assert!(is_commit(&signed.unwrap().commit));
    }

    #[test]
    fn the_signed_commit_is_found_and_fetched() {
        let folder = tempfile::tempdir().unwrap();
        let project = Project::new(folder.path(), "one", 7);
        let first = project.push(&[("a.txt", "one")]);
        project.sign(&first);
        let signed = project.read().unwrap();
        assert_eq!(signed.commit, first);

        let repo = folder.path().join("src");
        fs::create_dir(&repo).unwrap();
        let tools = Tools::default();
        git_quiet(&tools, &repo, &["init", "-q"]).unwrap();
        let fetch = |signed: &Signed| {
            fetch(
                &tools,
                signed,
                &repo,
                "refs/x/main",
                &CancelToken::new(),
                |_| {},
            )
        };
        fetch(&signed).unwrap();
        let has = |name: &str| git_quiet(&tools, &repo, &["rev-parse", "--verify", "-q", name]);
        assert_eq!(has("refs/x/main"), Ok(first.clone()));

        // Published but not signed: not the newest one, and not accepted when
        // the server hands it out instead.
        project.push(&[("a.txt", "two")]);
        assert_eq!(project.read().unwrap().commit, first);
        assert!(fetch(&signed).unwrap_err().contains("not the signed one"));
        assert_eq!(has("refs/x/main"), Ok(first));
        assert!(has("refs/vi-launcher/incoming").is_err());
    }

    #[test]
    fn a_signature_of_someone_else_or_for_another_project_does_not_count() {
        let folder = tempfile::tempdir().unwrap();
        let project = Project::new(folder.path(), "one", 7);
        let commit = project.push(&[("a.txt", "one")]);
        assert!(project.read().is_err(), "nothing is signed yet");

        let root = &project.root;
        let refs = format!("{commit} refs/heads/main\n{root} refs/rad/root\n");
        project.publish(refs.as_bytes(), &SigningKey::from_bytes(&[8; 32]));
        assert!(project.read().unwrap_err().contains("not the maintainer's"));

        // The maintainer's own signature for another of their projects.
        let elsewhere = tempfile::tempdir().unwrap();
        let other = Project::new(elsewhere.path(), "two", 7);
        assert_ne!(other.id, project.id);
        let refs = format!("{commit} refs/heads/main\n{} refs/rad/root\n", other.root);
        project.publish(refs.as_bytes(), &project.key);
        assert!(project.read().unwrap_err().contains("another project"));

        project.sign(&commit);
        assert_eq!(project.read().unwrap().commit, commit);
        // A server cannot pass one project off as another.
        let renamed = folder.path().join(format!("{}.git", other.id));
        fs::rename(&project.repo, renamed).unwrap();
        let posing = Project {
            id: other.id.clone(),
            ..project
        };
        assert!(posing.read().is_err());
    }
}
