# Configuring Azure DevOps

The Azure DevOps Connection node supports two operations: reading one work item and
creating a draft pull request. `read_ticket` is read-only. `create_pr` writes to the
selected repository and waits for approval of the exact target and content before it
sends the request.

## 1. Create a personal access token

In Azure DevOps, open **User settings → Personal access tokens → New Token**. Select
the organization, choose a short expiration, and grant only the scopes needed. Create
the token for one organization: Microsoft is retiring global PATs, and existing ones stop
working on January 27, 2027 ([announcement](https://devblogs.microsoft.com/devops/retirement-of-global-personal-access-tokens-in-azure-devops/)):

| Azure DevOps scope | Needed for |
|---|---|
| **Work Items: Read** (`vso.work`) | `read_ticket` |
| **Code: Read & write** (`vso.code_write`) | `create_pr` only |

The read operation only fetches work item details. The write scope is needed only when
the workflow will create a draft PR. See Microsoft's [PAT guidance](https://learn.microsoft.com/en-us/azure/devops/organizations/accounts/use-personal-access-tokens-to-authenticate?tabs=Windows%2F&view=azure-devops)
and [scope reference](https://learn.microsoft.com/en-us/azure/devops/integrate/get-started/authentication/oauth?view=azure-devops).
Keep the token private, do not put it in a repository, workflow, compose file or report,
and revoke it when it is no longer needed.

## 2. Save the personal connection

Open **Personal settings → Connections → Azure DevOps** and enter:

| Field | Value |
|---|---|
| **Base URL HTTPS** | `https://dev.azure.com` |
| **Personal token** | The organization-scoped PAT |

Save the settings. The token field is write-only: leaving it blank preserves the saved
token, while its remove control clears it. When replacing an expired or rotated PAT,
enter the new token and save.

## 3. Configure a Connection node

Choose **Azure DevOps** as the provider and set **Azure DevOps organization**,
**Project** and **Repository** on the node. The organization value is used to build
`https://dev.azure.com/{organization}`; the project and repository values select the
target. Organization, project and repository values must each be a single path
segment containing only ASCII letters, numbers, `-`, `_` or `.`. Both source and
target branch names may include `/`, as in `release/next`.

## 4. Use the supported operations

- **`read_ticket`** reads the work item whose numeric ID is in the node's **location**.
- **`create_pr`** opens a draft PR in the selected repository. The workflow's current
  checked-out branch is used as the source and must already exist in Azure Repos. The
  node's **location** sets the target branch; if it is empty, the target is `main`. The
  workflow name is used as the title and its report as the description. This operation
  does not create or push a branch or commit. See Microsoft's [create pull request API](https://learn.microsoft.com/en-us/rest/api/azure/devops/git/pull-requests/create?view=azure-devops-rest-7.1).

Before `create_pr` sends the write request, inspect the repository and target branch in
the node settings and the title and description in the run artifacts, then approve the
write. The approval is tied to the effect being reviewed. No other Azure DevOps
operations are implemented by this connector.
