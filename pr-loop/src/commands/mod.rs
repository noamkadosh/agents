//! One module per group of commands.

mod auto_merge;
mod carry;
mod cut;
mod matching;
mod record;
mod send;
mod settle;
mod view;

pub use auto_merge::auto_merge;
pub use carry::carry;
pub use cut::cut;
pub use record::{comments, record};
pub use send::{post, push, reply};
pub use settle::{decide, mark, new_series};
pub use view::{brief, status};

use crate::github;
use crate::state::Loop;
use crate::Args;

fn load(args: &Args) -> Result<(Loop, &str), String> {
    let path = args.need("result")?;
    Ok((Loop::load(path)?, path))
}

fn full_sha(sha: &str) -> bool {
    sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())
}

fn checked_out(checkout: &str) -> Result<String, String> {
    Ok(github::git(checkout, &["rev-parse", "HEAD"])?
        .trim()
        .to_owned())
}
