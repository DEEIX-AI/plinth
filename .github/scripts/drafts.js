// Pull request drafts: an external pull request into `dev` stays a draft until it links an issue.
//
// - Linked issue: a pull request that closes no issue ("Fixes #123" in the description, or an issue
//   linked under Development) becomes a draft at once.
// - A pull request this script made a draft is marked ready again once an issue is linked. One
//   that its author marks ready before that becomes a draft again.
// - A draft is closed 7 days after it became a draft or was reopened, whoever made it a draft.
//
// Pull requests by maintainers and bots, and those into `main`, are left alone. Every run inspects
// all open pull requests targeting `dev`.

module.exports = async ({ github, context, core }) => {
  if (!process.env.DRAFTS_TOKEN) {
    core.notice("DRAFTS_TOKEN is not set in the drafts environment; skipping PR draft triage.");
    return;
  }

  // Makes a pull request a draft, or marks it ready, as the owner of DRAFTS_TOKEN.
  const stage = async (mutation, id) => {
    const response = await fetch("https://api.github.com/graphql", {
      method: "POST",
      headers: {
        authorization: `bearer ${process.env.DRAFTS_TOKEN}`,
        "content-type": "application/json",
      },
      body: JSON.stringify({
        query: `mutation($id: ID!) { ${mutation}(input: { pullRequestId: $id }) { clientMutationId } }`,
        variables: { id },
      }),
    });
    const result = await response.json();
    if (!response.ok || result.errors) {
      throw new Error(`${mutation}: ${JSON.stringify(result.errors ?? result)}`);
    }
  };

  const MAINTAINERS = new Set(["loosand"]);
  const MARKER = "<!-- drafts -->";
  // Present while the pull request waits as a draft that this workflow made.
  const WAITING = "<!-- drafts: waiting -->";
  const DRAFT_DAYS = 7;
  const LARGE_PR_FILES = 12;
  const LARGE_PR_LINES = 600;
  const { owner, repo } = context.repo;
  const now = Date.now();
  const guide = `https://github.com/${owner}/${repo}/blob/HEAD/.github/CONTRIBUTING.md#pull-request-review`;

  const query = `query($owner: String!, $repo: String!, $cursor: String) {
    repository(owner: $owner, name: $repo) {
      pullRequests(states: OPEN, baseRefName: "dev", first: 50, after: $cursor) {
        pageInfo { hasNextPage endCursor }
        nodes {
          id number isDraft createdAt additions deletions changedFiles
          author { login __typename }
          closingIssuesReferences(first: 1) { totalCount }
          timelineItems(itemTypes: [CONVERT_TO_DRAFT_EVENT, REOPENED_EVENT], last: 1) {
            nodes {
              ... on ConvertToDraftEvent { createdAt }
              ... on ReopenedEvent { createdAt }
            }
          }
        }
      }
    }
  }`;

  const pulls = [];
  for (let cursor = null; ;) {
    const page = (await github.graphql(query, { owner, repo, cursor })).repository.pullRequests;
    pulls.push(...page.nodes);
    if (!page.pageInfo.hasNextPage) break;
    cursor = page.pageInfo.endCursor;
  }

  const botComment = async (number) => {
    const comments = await github.paginate(github.rest.issues.listComments,
      { owner, repo, issue_number: number, per_page: 100 });
    return comments.find((item) => item.user.type === "Bot" && item.body.includes(MARKER));
  };

  const say = async (number, previous, body) => {
    if (previous?.body === body) return;
    if (previous) await github.rest.issues.updateComment({ owner, repo, comment_id: previous.id, body });
    else await github.rest.issues.createComment({ owner, repo, issue_number: number, body });
  };

  const sizeHint = (pr) => {
    const totalLines = (pr.additions ?? 0) + (pr.deletions ?? 0);
    if ((pr.changedFiles ?? 0) > LARGE_PR_FILES || totalLines > LARGE_PR_LINES) {
      return "\n\nNote: this pull request touches a large surface area "
        + `(${pr.changedFiles} files, +${pr.additions}/-${pr.deletions}). `
        + "Maintainers prefer small, single-concern pull requests and may ask to split unrelated changes.";
    }
    return "";
  };

  const waiting = (pr, linked) => [
    MARKER,
    WAITING,
    "Thank you for your contribution. This pull request is a draft, and drafts are not reviewed, until an issue is linked:",
    "",
    `- [${linked ? "x" : " "}] Link the issue it resolves: write \`Fixes #123\` in the description, or link the issue under Development. If there is no issue yet, open one first.`,
    "",
    `It is marked ready for review once linked. A draft is closed ${DRAFT_DAYS} days after it became a draft or was reopened. See [Pull Request Review](${guide}).${sizeHint(pr)}`,
  ].join("\n");

  const failed = [];
  for (const pr of pulls) {
    try {
      const author = pr.author;
      if (!author || author.__typename === "Bot" || MAINTAINERS.has(author.login.toLowerCase())) continue;
      const linked = pr.closingIssuesReferences.totalCount > 0;

      if (!pr.isDraft) {
        if (linked) continue;
        await stage("convertPullRequestToDraft", pr.id);
        await say(pr.number, await botComment(pr.number), waiting(pr, linked));
        core.info(`#${pr.number}: made a draft.`);
        continue;
      }

      const previous = await botComment(pr.number);
      const ours = previous?.body.includes(WAITING);
      if (ours) {
        if (linked) {
          await stage("markPullRequestReadyForReview", pr.id);
          await say(
            pr.number,
            previous,
            `${MARKER}\nThank you! This pull request is now ready for review.${sizeHint(pr)}`,
          );
          core.info(`#${pr.number}: marked ready for review.`);
          continue;
        }
        await say(pr.number, previous, waiting(pr, linked));
      }

      const since = Date.parse(pr.timelineItems.nodes[0]?.createdAt ?? pr.createdAt);
      if (now - since < DRAFT_DAYS * 24 * 60 * 60 * 1000) continue;
      // A draft this workflow made stays its own after closing, so it is marked ready once
      // reopened and linked.
      await say(pr.number, previous, [
        MARKER,
        ...(ours ? [WAITING] : []),
        `Closing this pull request: it has been a draft for ${DRAFT_DAYS} days. Reopen it once it is ready for review.`,
      ].join("\n"));
      await github.rest.pulls.update({ owner, repo, pull_number: pr.number, state: "closed" });
      core.info(`#${pr.number}: closed after ${DRAFT_DAYS} days as a draft.`);
    } catch (error) {
      // One pull request that fails does not stop the others.
      core.error(`#${pr.number}: ${error.message}`);
      failed.push(pr.number);
    }
  }
  if (failed.length) core.setFailed(`Failed on ${failed.map((n) => `#${n}`).join(", ")}.`);
};
