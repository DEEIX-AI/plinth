# Plinth Assistant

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

## Posting as Plinth Assistant

The preview shows the [Plinth mark](../assets/brand/mark.svg) alongside the app name. On an issue, GitHub supplies the avatar and the `plinth-assistant` bot identity. The workflow never falls back to posting with the default Actions token.

1. A personally owned GitHub App must allow installation on **Any account** to reach an organization repository. For **Plinth Assistant**, disable webhooks and grant **Issues → Read and write**. On DEEIX-AI, choose **Only select repositories** and select only `plinth`.
2. Under the app's display settings, upload the brand mark as a square PNG. To export it, run `rsvg-convert -w 200 -h 200 -o plinth-assistant.png .github/assets/brand/mark.svg` from the repository root.
3. Set the Actions variable `PLINTH_ASSISTANT_CLIENT_ID` to the app's client ID. Generate a [private key](https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/managing-private-keys-for-github-apps) and store the entire PEM as the repository Actions secret `PLINTH_ASSISTANT_PRIVATE_KEY`. Keep it out of the checkout and logs.
4. The publishing job uses the key to obtain a short-lived installation token limited to Issues in `DEEIX-AI/plinth`. The preview job receives neither the key nor this token. The app key itself can authenticate for any installation of the app. Restrict workflow write access and rotate the key if it is exposed.

## Optional automatic replies

Leave `PLINTH_ISSUE_REVIEW_AUTO` unset for previews only. Set this Actions **variable** to `true` to allow new issues to trigger inference, a comment and at most one missing type label (`bug`, `enhancement`, `documentation` or `question`). Remove the variable to stop future automatic reviews. Cancel any in-flight runs separately. Anyone who can open an issue can consume quota in this mode.

The model receives the issue title and up to 2,400 characters of the filtered body. Local matching selects up to four public issue titles and numbers from the 100 most recently updated issues and PRs, excluding PRs, plus up to two descriptions from the [settings schema](../../docs/schemas/config-v1.schema.json). The script skips `[no-ai]` reports, bots, locked issues and common sensitive patterns. Filtering is imperfect. Follow the [privacy guidance](../../docs/privacy.md#reporting-a-problem).

Only the separate publishing job has issue write access. It checks the original issue again and skips changed reports or discussions that have already received a reply. The label and comment use separate requests. A failed comment can leave an added label in place. The job never closes an issue.

Run offline tests with `node --test .github/issue-review/*.test.mjs`.
