# myproj

Notes for working in this repository.

## Package manager

Use pnpm for every install. Never run npm or yarn here, the lockfile is pnpm-lock.yaml.

## Testing

Run `pnpm test` before every commit.
Integration tests need a local Redis on port 6379.

## Deploys

Deploys go out from the main branch only, after the release checklist is complete.

## Local env

Keep the key in 1Password: op://Dev/openai/api-key
export OPENAI_API_KEY=sk-proj-FAKEFAKEFAKEFAKEFAKEFAKE12345678
