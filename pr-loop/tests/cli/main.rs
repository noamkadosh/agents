//! `pr-loop` run as the built program.
// Each module is `cfg(test)` so the helpers may unwrap on every clippy version the repo runs.

#[cfg(test)]
mod auto_merge;
#[cfg(test)]
mod checks;
#[cfg(test)]
mod closing;
#[cfg(test)]
mod comments;
#[cfg(test)]
mod cut;
#[cfg(test)]
mod cut_above;
#[cfg(test)]
mod cut_branch_work;
#[cfg(test)]
mod cut_refusals;
#[cfg(test)]
mod cut_rules;
#[cfg(test)]
mod cut_search;
#[cfg(test)]
mod cut_stack;
#[cfg(test)]
mod cut_sub_pr;
#[cfg(test)]
mod fixture;
#[cfg(test)]
mod identities;
#[cfg(test)]
mod rounds;
#[cfg(test)]
mod writes;
