use crate::update_pr::command::refused_workflow;

#[test]
fn recognizes_workflow_refusals() {
    assert!(refused_workflow(
        "! [remote rejected] x (refusing to allow a GitHub App to create or update workflow `a.yml` without `workflows` permission)"
    ));
    assert!(refused_workflow(
        "refusing to allow an OAuth App to create or update workflow `a.yml` without `workflow` scope"
    ));
    assert!(refused_workflow(
        "refusing to allow a Personal Access Token to create or update workflow `a.yml` without `workflow` scope"
    ));
    assert!(!refused_workflow("denied by policy"));
    assert!(!refused_workflow("refusing to allow deletion"));
}
