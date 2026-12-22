# Plinth issue review

The [workflow](../workflows/issue-review.yml) starts in **preview mode**. It reviews one open public Plinth issue in Chinese or English. It does not inspect private reports, browse links or run submitted code. A similar title is a lead for a maintainer to check. The bot cannot establish that a bug reproduces.

## Try a preview

For a local preview, sign in to `gh` and the Cloudflare `cf` CLI, select the intended Cloudflare account and use Node 22 or later. From the repository root, run the following with an open issue number.

```sh
node .github/issue-review/run.mjs 401
```

This prints the suggestion locally. Both local and Actions previews send the filtered input to [Workers AI](https://developers.cloudflare.com/workers-ai/platform/pricing/) and consume inference quota. Each eligible review makes one inference request, with no retries or fallback provider. Use Workers Free for a hard daily cutoff. On Workers Paid, other activity in the account shares the free allocation and overages can incur charges.

For GitHub Actions, set two repository secrets under **Settings → Secrets and variables → Actions**.

| Secret | Value |
| --- | --- |
| `PLINTH_WORKERS_AI_ACCOUNT_ID` | Cloudflare account ID |
| `PLINTH_WORKERS_AI_TOKEN` | Dedicated API token scoped to that account with [Workers AI Read](https://developers.cloudflare.com/api/ai/methods/run-model/) for inference |

After the workflow reaches `dev`, select **Actions → Issue review → Run workflow**, choose `dev` and enter the issue number. Read the **public** run summary. Manual runs have read-only GitHub permissions even when automatic reviews are enabled. Missing credentials skip the review.

## Optional automatic replies

Leave `PLINTH_ISSUE_REVIEW_AUTO` unset for previews only. Set this Actions **variable** to `true` to allow new issues to trigger inference, a comment and at most one missing type label (`bug`, `enhancement`, `documentation` or `question`). Remove the variable to stop future automatic reviews. Cancel any in-flight runs separately. Anyone who can open an issue can consume quota in this mode.

The model receives the issue title and up to 2,400 characters of the filtered body. Local matching selects up to four public issue titles and numbers from the 100 most recently updated issues and PRs, excluding PRs, plus up to two descriptions from the [settings schema](../../docs/schemas/config-v1.schema.json). The script skips `[no-ai]` reports, bots, locked issues and common sensitive patterns. Filtering is imperfect. Follow the [privacy guidance](../../docs/privacy.md#reporting-a-problem).

Only the separate publishing job has issue write access. It checks the original issue again and skips changed reports or discussions that have already received a reply. The label and comment use separate requests. A failed comment can leave an added label in place. The job never closes an issue.

Run offline tests with `node --test .github/issue-review/*.test.mjs`.
