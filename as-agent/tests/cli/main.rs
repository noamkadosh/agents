//! `as-agent` run as the built program, against a pretend GitHub and stand-in `gh` and `git`,
//! or a real `git` for the pushes.
// Each module is `cfg(test)` so the helpers may unwrap on every clippy version the repo runs.

#[cfg(test)]
mod fixture;
#[cfg(test)]
mod git;
#[cfg(test)]
mod git_local;
#[cfg(test)]
mod git_secrets;
#[cfg(test)]
mod github_git;
#[cfg(test)]
mod hosts;
#[cfg(test)]
mod repo;
#[cfg(test)]
mod run;
#[cfg(test)]
mod whoami;
