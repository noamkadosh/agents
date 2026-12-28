//! The GraphQL reads, for what REST does not give.

use super::json;
use crate::state::Loop;
use serde_json::Value;

pub fn owner_and_name(state: &Loop) -> Result<(&str, &str), String> {
    state
        .repo
        .split_once('/')
        .ok_or_else(|| "--repo is not owner/name".to_owned())
}

/// Every page of a GraphQL query on one PR of the repo.
fn paged(state: &Loop, query: &str, number: u64) -> Result<Value, String> {
    let (owner, repo) = owner_and_name(state)?;
    json(
        state,
        &[
            "api",
            "graphql",
            "--paginate",
            "--slurp",
            "-f",
            query,
            "-f",
            &format!("owner={owner}"),
            "-f",
            &format!("repo={repo}"),
            "-F",
            &format!("pr={number}"),
        ],
    )
}

/// The CODEOWNERS file GitHub goes by on the default branch: the first of its three places.
pub fn codeowners(state: &Loop) -> Result<Option<String>, String> {
    const QUERY: &str = "query=query($owner:String!,$repo:String!){repository(owner:$owner,name:$repo){dotGithub:object(expression:\"HEAD:.github/CODEOWNERS\"){... on Blob{text}} root:object(expression:\"HEAD:CODEOWNERS\"){... on Blob{text}} docs:object(expression:\"HEAD:docs/CODEOWNERS\"){... on Blob{text}}}}";
    let (owner, repo) = owner_and_name(state)?;
    let answer = json(
        state,
        &[
            "api",
            "graphql",
            "-f",
            QUERY,
            "-f",
            &format!("owner={owner}"),
            "-f",
            &format!("repo={repo}"),
        ],
    )?;
    let files = &answer["data"]["repository"];
    if !files.is_object() {
        return Err("GitHub gave no repository to read CODEOWNERS from".to_owned());
    }
    Ok(["dotGithub", "root", "docs"]
        .into_iter()
        .find_map(|place| files[place]["text"].as_str())
        .map(str::to_owned))
}

/// The first comment id of every resolved review thread.
pub fn resolved_threads(state: &Loop) -> Result<Vec<u64>, String> {
    const QUERY: &str = "query=query($owner:String!,$repo:String!,$pr:Int!,$endCursor:String){repository(owner:$owner,name:$repo){pullRequest(number:$pr){reviewThreads(first:100,after:$endCursor){pageInfo{hasNextPage endCursor} nodes{isResolved comments(first:1){nodes{databaseId}}}}}}}";
    let pages = paged(state, QUERY, state.pr)?;
    Ok(pages
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|page| {
            page["data"]["repository"]["pullRequest"]["reviewThreads"]["nodes"]
                .as_array()
                .into_iter()
                .flatten()
        })
        .filter(|thread| thread["isResolved"] == true)
        .filter_map(|thread| thread["comments"]["nodes"][0]["databaseId"].as_u64())
        .collect())
}

/// What `cut` reads of an earlier base of a PR, one node per change.
pub fn base_changes(state: &Loop, number: u64) -> Result<Vec<Value>, String> {
    const QUERY: &str = "query=query BaseChanges($owner:String!,$repo:String!,$pr:Int!,$endCursor:String){repository(owner:$owner,name:$repo){pullRequest(number:$pr){timelineItems(first:100,after:$endCursor,itemTypes:[BASE_REF_CHANGED_EVENT,AUTOMATIC_BASE_CHANGE_SUCCEEDED_EVENT]){pageInfo{hasNextPage endCursor} nodes{... on BaseRefChangedEvent{previousRefName} ... on AutomaticBaseChangeSucceededEvent{oldBase}}}}}}";
    timeline(state, number, QUERY)
}

pub fn force_pushes(state: &Loop, number: u64) -> Result<Vec<Value>, String> {
    const QUERY: &str = "query=query ForcePushes($owner:String!,$repo:String!,$pr:Int!,$endCursor:String){repository(owner:$owner,name:$repo){pullRequest(number:$pr){timelineItems(first:100,after:$endCursor,itemTypes:[HEAD_REF_FORCE_PUSHED_EVENT]){pageInfo{hasNextPage endCursor} nodes{... on HeadRefForcePushedEvent{beforeCommit{oid}}}}}}}";
    timeline(state, number, QUERY)
}

/// Every node of a PR's timeline that `query` asks for.
fn timeline(state: &Loop, number: u64, query: &str) -> Result<Vec<Value>, String> {
    let pages = paged(state, query, number)?;
    let none = || format!("GitHub gave no timeline for PR #{number}");
    let mut nodes = Vec::new();
    for page in pages.as_array().ok_or_else(none)? {
        let items = &page["data"]["repository"]["pullRequest"]["timelineItems"]["nodes"];
        nodes.extend(items.as_array().ok_or_else(none)?.clone());
    }
    Ok(nodes)
}
