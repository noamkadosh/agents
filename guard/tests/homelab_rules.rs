//! The homelab repo's `.claude/agent-guard.toml`, run by the real guard: a mistyped pattern there
//! would otherwise let the command through without a sound. Homelab passes its live file in through
//! `homelabRules` in package.nix; `tests/fixtures/homelab-rules.toml` is a copy for this repo's own run.
#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration-test helpers sit outside #[test] fns, so clippy treats them as production; a failed setup should fail the test"
)]
#[expect(
    dead_code,
    reason = "helpers shared across test crates; not every crate uses all"
)]
mod common;
use common::{unique, Guard};

fn rules() -> String {
    let path = std::env::var("HOMELAB_GUARD_RULES").unwrap_or_else(|_| {
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/homelab-rules.toml"
        )
        .into()
    });
    std::fs::read_to_string(&path).expect("the repo rules file is readable")
}

/// A fresh checkout holding the repo's rules.
fn checkout(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("agent-guard-homelab-{name}-{}", unique()));
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::create_dir_all(dir.join(".claude")).unwrap();
    std::fs::write(dir.join(".claude/agent-guard.toml"), rules()).unwrap();
    dir
}

/// Judges each command as if run in a checkout holding the rules, expecting `decision`.
fn expect(name: &str, decision: Option<&str>, commands: &[&str]) {
    let dir = checkout(name);
    let guard = Guard::new();
    let wrong: Vec<_> = commands
        .iter()
        .filter_map(|command| {
            let event = serde_json::json!({
                "tool_name": "Bash",
                "tool_input": { "command": command },
                "cwd": dir,
            });
            let out = guard.run(&["pre-tool-use"], &event.to_string());
            // An allowed command prints nothing, so the reason is read only after the decision.
            let right = out.decision().as_deref() == decision
                && (decision.is_none() || out.reason().contains("repo:"));
            (!right).then(|| format!("{command}: {}", out.stdout))
        })
        .collect();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(
        wrong.is_empty(),
        "expected {decision:?}:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn opening_or_changing_secrets_is_denied() {
    expect(
        "secrets",
        Some("deny"),
        &[
            "sops -d secrets/servers.yaml",
            "sops --decrypt secrets/servers.yaml",
            "sops decrypt secrets/servers.yaml | yq .foo",
            "sops -e -i secrets/servers.yaml",
            "sops encrypt secrets/servers.yaml",
            "sops secrets/servers.yaml",
            "sops my-secrets.yaml",
            "sops \"$FILE\"",
            "sops edit secrets/servers.yaml",
            "sops updatekeys -y secrets/servers.yaml",
            "sops rotate -i secrets/servers.yaml",
            "sops -r secrets/servers.yaml",
            "sops set secrets/servers.yaml '[\"a\"]' '\"b\"'",
            "sops unset secrets/servers.yaml '[\"a\"]'",
            "sops exec-env secrets/servers.yaml env",
            "sops exec-file secrets/servers.yaml 'cat {}'",
            "sops --config .sops.yaml -d secrets/servers.yaml",
            "sops --verbose -d secrets/servers.yaml",
            "sops --hc-vault-transit x -e secrets/servers.yaml",
            "cd systems/services && sops -d secrets/servers.yaml",
            "SOPS_AGE_KEY_FILE=/k sops -d secrets/servers.yaml",
            "sudo sops -d secrets/servers.yaml",
            "sudo -E /run/current-system/sw/bin/sops -d secrets/servers.yaml",
            "nix shell nixpkgs#sops -c sops -d secrets/servers.yaml",
            "nix develop -c bash -c 'sops -d secrets/servers.yaml'",
            "nix run nixpkgs#sops -- -d secrets/servers.yaml",
            "ssh services 'sops -d /etc/nixos/secrets/servers.yaml'",
            "ssh -p 22 services sops -d /etc/nixos/secrets/servers.yaml",
            "sudo -u noam sops -d secrets/servers.yaml",
            "nix run nixpkgs#sops decrypt secrets/servers.yaml",
            "nix --max-jobs 2 run nixpkgs#sops -- -d secrets/servers.yaml",
            "nix-shell -p sops --run 'sops -d secrets/servers.yaml'",
            "direnv exec systems/services sops -d secrets/servers.yaml",
            "nix develop -c bash -c 'set -e\ncd systems/services\nsops -d secrets/servers.yaml'",
            "sudo SOPS_AGE_KEY_FILE=/var/lib/sops-nix/key.txt sops -d secrets/servers.yaml",
            "sudo env -u FOO SOPS_AGE_KEY_FILE=/k sops -d secrets/servers.yaml",
            "nix develop -c timeout 30 sops decrypt secrets/servers.yaml",
            "sudo sh -c 'sops \"$FILE\"'",
            "nix develop -c sh -c 'cd systems/services && sops -d secrets/servers.yaml'",
            "ssh -q services -t sops -d /etc/nixos/secrets/servers.yaml",
            "sops decrypt --hc-vault-transit x secrets/servers.yaml",
            "sops decrypt -i secrets/servers.yaml",
            "sops decrypt --output-type json secrets/servers.yaml",
            "sops keyservice",
            "sops decrypt --help secrets/servers.yaml",
            r#"echo "$(sops -d secrets/servers.yaml)""#,
            "cat <(sops -d secrets/servers.yaml)",
            r#"echo "$(cd systems/services && sops -d secrets/servers.yaml)""#,
            r#"echo "$(cat x.yaml | sops -d /dev/stdin)""#,
            r#"echo "`sops -d secrets/x.yaml`""#,
            "echo `sops -d secrets/x.yaml`",
            "cat <(cd a && sops -d x.yaml)",
            r#"export K="$(cd a && sops -d x.yaml)""#,
            "K=$(sops -d x.yaml)",
            r#"bash -c 'echo "$(sops -d x.yaml)"'"#,
            r#"echo "$(echo "$(sops -d x.yaml)")""#,
            "sops --config X secrets/x.yaml",
            "sops --config X decrypt secrets/x.yaml",
            "sops --config X --verbose updatekeys secrets/x.yaml",
            "sops --check-for-updates -d secrets/x.yaml",
            r#"sops --extract='["k"]["sub key"]' -d secrets/x.yaml"#,
            r#"sops --output="/tmp/a b" --decrypt secrets/x.yaml"#,
            r#"sops --config="my dir/.sops.yaml" -d secrets/x.yaml"#,
            r#"nix run "git+file://$(git rev-parse --show-toplevel)?dir=systems/services#sops" -- decrypt x.yaml"#,
            "SOPS_AGE_KEY=$(cat key.txt) sops -d secrets/x.yaml",
            "SOPS_AGE_KEY=`cat key.txt` sops -d secrets/x.yaml",
            "sops --config $(git rev-parse --show-toplevel)/.sops.yaml -d secrets/x.yaml",
            r#""$(nix build --print-out-paths .#sops)/bin/sops" -d secrets/x.yaml"#,
            r#"direnv exec "$(git rev-parse --show-toplevel)" sops -d secrets/x.yaml"#,
        ],
    );
}

#[test]
fn activating_or_deploying_a_machine_asks() {
    expect(
        "activation",
        Some("ask"),
        &[
            "sudo nixos-rebuild switch --flake .#services",
            "nixos-rebuild switch --flake .#raspberry_pi --target-host admin@raspberrypi",
            "sudo nixos-rebuild test --flake .#framework16",
            "sudo nixos-rebuild boot --flake .#framework16",
            "sudo -E nixos-rebuild --flake .#services switch",
            "timeout 600 sudo nixos-rebuild switch --flake .#services",
            "ssh services sudo nixos-rebuild switch",
            "ssh services 'cd /etc/nixos && sudo nixos-rebuild switch'",
            "nix shell nixpkgs#nixos-rebuild -c nixos-rebuild switch --flake .#services",
            "deploy",
            "deploy .#services",
            "deploy --skip-checks .#services",
            "NIXPKGS_ALLOW_INSECURE=1 deploy .#services -- --impure",
            "nix develop -c deploy .#raspberry_pi",
            "nix develop -c deploy --skip-checks .#raspberry_pi",
            "nix run github:serokell/deploy-rs -- .#services",
            "nix run .#deploy -- deploy services",
            "nix run .#deploy -- rollback services 42",
            "nix run --max-jobs 2 .#deploy -- reconcile raspberry_pi 42",
            "nix run \"git+file://$PWD#deploy\" -- deploy framework16",
            "nix run .#deploy deploy services",
            "sudo nix run .#deploy -- deploy services",
            "ssh services 'nix run .#deploy -- rollback services 42'",
            "nix run nixpkgs#nixos-rebuild -- switch --flake .#services",
            "ssh services 'set -e\ncd /etc/nixos\nsudo nixos-rebuild switch'",
            "sudo ./result/bin/switch-to-configuration switch",
            "ssh services sudo /nix/var/nix/profiles/system-42-link/bin/switch-to-configuration switch",
            "nix develop ./systems/services -c deploy --hostname 10.0.0.1 --ssh-opts '-i /k' .#services",
            "nix develop -c deploy",
            "nix develop -c deploy ./systems/services",
            "nix develop -c sh -c 'cd systems/services\nset -e\ndeploy .'",
            "nix-shell -p deploy-rs --run 'deploy .#services'",
            "direnv exec systems/services deploy .#services",
            "nix run github:serokell/deploy-rs .#services",
            "sudo NIXPKGS_ALLOW_INSECURE=1 nixos-rebuild switch --flake .#services --impure",
            "nix develop ./systems/services -c env NIXPKGS_ALLOW_INSECURE=1 deploy .#services -- --impure",
            "ssh services sudo env NIXPKGS_ALLOW_INSECURE=1 nixos-rebuild switch",
            "ssh services 'timeout 600 sudo -E nixos-rebuild switch'",
            "sudo timeout -k 5 600 nixos-rebuild boot --flake .#services",
            "sudo sh -eu -c '\n  \"$candidate/bin/switch-to-configuration\" switch\n'",
            "set -eu\nsudo sh -eu -c '\n  candidate=$(cat /root/task-217-candidate-system)\n  \"$candidate/bin/switch-to-configuration\" switch\n  current=$(readlink -f /run/current-system)\n'",
            "sudo bash -euo pipefail -c '\"$candidate\"/bin/switch-to-configuration switch'",
            "ssh services \"sudo sh -c 'cd /etc/nixos && nixos-rebuild switch'\"",
            "ssh services 'sudo nixos-rebuild switch; systemctl --failed'",
            "sudo su -c 'cd /etc/nixos && nixos-rebuild switch'",
            "ssh services -t sudo nixos-rebuild switch",
            "ssh -tp 22 -i ~/.ssh/k services sudo nixos-rebuild switch",
            "ssh -p22 -o BatchMode=yes services -- sudo nixos-rebuild switch",
            "nix run .#homelab-deploy -- deploy services",
            "nix shell .#homelab-deploy -c homelab-deploy rollback services 42",
            "./result/bin/homelab-deploy deploy services",
            "sudo sh -c '# don'\"'\"'t stop\nnixos-rebuild switch'",
            "sudo sh -c 'set -e\n# don'\"'\"'t stop\nnixos-rebuild switch'",
            r#"sudo NIX_SSHOPTS="-p 22 -i k" nixos-rebuild switch"#,
            r#"ssh -o "StrictHostKeyChecking no" services sudo nixos-rebuild switch"#,
            "sudo -p 'pw for me' nixos-rebuild switch",
            "ssh -o 'ProxyCommand ssh -W %h:%p j' services deploy",
            "out=$(deploy .#services 2>&1)",
            r#"nix run "$(git rev-parse --show-toplevel)#deploy" -- deploy services"#,
            r#"nix run "$(git rev-parse --show-toplevel)#homelab-deploy" -- deploy services"#,
            r#"nix run "$(git rev-parse --show-toplevel)#nixos-rebuild" -- switch"#,
            "K=$(cat f) deploy .#services",
            "sudo $(nix build --print-out-paths .#x)/bin/switch-to-configuration switch",
            r#"sudo "$(nix build --print-out-paths .#x)/bin/switch-to-configuration" switch"#,
            r#"ssh "root@$(tailscale ip -4 services)" nixos-rebuild switch"#,
            "ssh root@$(tailscale ip -4 services) nixos-rebuild switch",
            r#"nixos-rebuild --flake ".#$(hostname | cut -d. -f1)" switch"#,
            "nixos-rebuild --flake .#$(hostname | cut -d. -f1) switch",
            r#""$(nix build --print-out-paths .#d)/bin/deploy" .#services"#,
            r#""$(nix build --print-out-paths .#d)/bin/homelab-deploy" deploy services"#,
            r#"env -C "/tmp/my dir" deploy .#services"#,
            r#"sudo --chdir="/tmp/my dir" deploy .#services"#,
        ],
    );
}

#[test]
fn checks_builds_and_mentions_pass() {
    expect(
        "pass",
        None,
        &[
            "sops filestatus secrets/servers.yaml",
            "nix shell nixpkgs#sops -c sops filestatus secrets/servers.yaml",
            "nix shell nixpkgs#sops --command sops filestatus secrets/servers.yaml",
            "nix run nixpkgs#sops -- filestatus secrets/servers.yaml",
            "sops --help",
            "sops -h",
            "sops --version",
            "sops -v",
            "nixos-rebuild build --flake .#services",
            "sudo nixos-rebuild build --flake .#services",
            "nixos-rebuild dry-build --flake ./systems/framework16#framework16",
            "nix run .#deploy -- status services",
            "nix build .#nixosConfigurations.services.config.system.build.toplevel",
            "nix develop -c cargo test",
            "ssh services ls deploy",
            "ls deployment",
            "bash deployment/tests/readme-contract.sh",
            "rg 'sops -d' systems",
            "rg 'nixos-rebuild switch' docs",
            "echo deploy .#services",
            "git commit --dry-run -m 'docs: nixos-rebuild switch and sops -d'",
            "cat systems/services/.sops.yaml",
            "nix-shell -p sops --run 'sops filestatus secrets/servers.yaml'",
            "nix run nixpkgs#nixos-rebuild -- build --flake .#services",
            "ssh services 'nixos-rebuild build && echo test'",
            "nix run .#deploy status services",
            "deploy --help",
            "deploy --version",
            "ssh services 'grep -rn sops /etc/nixos'",
            "nix shell nixpkgs#ripgrep -c rg sops ./systems",
            "nix develop -c git commit --dry-run -m 'docs: explain sops decrypt'",
            "nix develop -c rg 'nixos-rebuild switch' docs",
            "ssh services \"journalctl | grep 'nixos-rebuild switch'\"",
            "sudo env FOO=1 nixos-rebuild build --flake .#services",
            "sudo timeout 5 sops filestatus secrets/servers.yaml",
            "nix develop -c rg 'sops -d|nixos-rebuild switch' docs",
            "nix develop -c git commit -m 'docs: guard\n\ndeploy now asks first'",
            "nix develop -c rg 'x|sops -d' docs",
            "sudo rg 'x; nixos-rebuild switch' /etc",
            "ssh services \"journalctl | grep -E 'x|nixos-rebuild switch'\"",
            "nix-shell -p ripgrep --run \"rg 'x|sops -d' docs\"",
            "ssh -q services grep sops /etc/nixos/flake.nix",
            "ssh -tt services ls deploy /etc",
            "nix run .#homelab-deploy -- status services",
            "./result/bin/homelab-deploy status services",
            "nix build .#homelab-deploy",
            "sops decrypt --help",
            "sops exec-env -h",
            "nix run nixpkgs#sops -- decrypt --help",
            "sops decrypt --help 2>&1 | head",
            "sudo -u deploy ls /etc",
            r#"ssh -o "StrictHostKeyChecking no" services ls deploy"#,
            "sudo git commit --dry-run -m 'docs; deploy now asks'",
            "sops --config X filestatus f",
            "sops --config=X filestatus f",
            "sops --verbose filestatus f",
            "find . -name deploy -exec ls {} +",
            "git commit --dry-run -m 'docs: `sops -d` is denied'",
            "rg '`sops -d`' docs",
            "echo '`sops -d x`'",
            "git commit --dry-run -m 'docs: $(sops -d x.yaml) is denied'",
            "rg -F '$(sops -d' docs",
            "git commit --dry-run -m \"$(cat <<'EOF'\ndocs: say $(sops -d x) is denied\nEOF\n)\"",
            "rg '<(deploy|rollback)>' docs",
            "rg 'Vec<(deploy|x)>' src",
            r#"echo "host: $(ssh services uptime); deploy done""#,
            r#"echo "result: $(nixos-rebuild build --flake .#services --print-out-paths) passes the boot check""#,
            r#"echo "$(nixos-rebuild build --flake .#x)" test"#,
            r#"echo "\$(sops -d x)""#,
            "ls # $(sops -d x)",
            r#"gh pr comment 1 --body "$(printf '%s\n' 'Guard rules' 'deploy asks; sops -d x is denied')""#,
            r#"gh pr comment 1 --body "$(printf '%s\n' "Guard rules" "deploy asks; sops -d x is denied")""#,
            r#"ssh "root@$(tailscale ip -4 services)" uptime"#,
            r#"nixos-rebuild build --flake ".#$(hostname | cut -d. -f1)""#,
            r#"nixos-rebuild build --flake ".#x"; echo "ran the test ""#,
            r#"sudo sh -c 'nixos-rebuild build --flake ".#x"; echo "a" test'"#,
            r#"cat "$(nix build --print-out-paths .#sops)/bin/sops""#,
            "K=$(cat f) ls deploy",
        ],
    );
}

#[test]
fn npm_is_denied() {
    expect(
        "package-managers",
        Some("deny"),
        &[
            "npm install",
            "npm i react",
            "npm ci",
            "npm add --save-exact zod",
            "npm uninstall zod",
            "npm update",
            "npm dedupe",
            "npm audit fix",
            "npm pkg set type=module",
            "npm run build",
            "npm test",
            "npm start",
            "npm exec tsc",
            "cd apps/workouts && npm ci",
            "npm --prefix apps/workouts ci",
            "npm ci --prefix apps/workouts",
            "npm -w app run build",
            "npm audit --fix",
            "npm ci>/dev/null",
            "npm ci</dev/null",
            "npm inst",
            "npm inst zod",
            "npm",
            "npm init",
            "npm shrinkwrap",
            "npm --omit dev ci",
            "npm version patch",
            "npm version 1.2.3",
            "npm audit fix --force",
            "npm audit --omit dev fix",
            "npm --prefix x ci",
            "npm -w view install",
            "npm -C ls install",
            "npm view x && npm install",
            "npm view x; pnpm migrate",
            "npm config list",
        ],
    );
}

#[test]
fn pnpm_is_denied() {
    expect(
        "package-managers",
        Some("deny"),
        &[
            "pnpm install",
            "pnpm i",
            "pnpm -C apps/planner add zod",
            "pnpm --filter planner build",
            "pnpm -r test",
            "pnpm typecheck",
            "pnpm build:shared",
            "pnpm tsc --noEmit",
            "pnpm import",
            "pnpm ci",
            "pnpm --prefix apps/planner install",
            "pnpm audit --fix",
            "pnpm audit --prod --fix",
            "pnpm install>log.txt",
            "pnpm migrate",
            "pnpm test:unit",
            "pnpm@9 i",
            "pnpm approve-builds",
            "pnpm audit --fix=override",
            "pnpm audit --ignore-unfixable",
            "pnpm -C apps/planner install",
            "pnpm --filter list build",
            "pnpm run help",
            "pnpm exec vitest --help",
            "pnpm build --help",
            "pnpm -w run list",
            "pnpm -w migrate",
            "pnpm --workspace-root exec why",
            "pnpm store prune",
            "pnpm licenses",
            "pnpm --offline install",
            "pnpm --silent migrate",
            "pnpm --reporter=silent install",
            "pnpm whoami",
            "pnpm v react",
        ],
    );
}

#[test]
fn yarn_is_denied() {
    expect(
        "package-managers",
        Some("deny"),
        &[
            "yarn",
            "yarn --frozen-lockfile",
            "yarn 2>&1",
            "yarn --cwd apps/workouts",
            "yarn && yarn build",
            "yarn add zod",
            "yarn workspace app add zod",
            "yarn test",
            "yarn --check-files",
            "yarn --verbose",
            "yarn --har",
            "yarn --immutable-cache --inline-builds",
            "yarn --network-timeout 100000",
            "yarn --mode=skip-build",
            "yarn>log.txt",
            "yarn migrate",
            "yarn workspaces foreach run build",
            "yarn version",
            "yarn view react",
            "yarn ls",
            "yarn root",
            "yarn prefix",
            "yarn whoami",
            "yarn v react",
            "yarn store path",
            "yarn licenses list",
            "yarn bin tsc",
        ],
    );
}

#[test]
fn bun_test_is_denied() {
    expect(
        "package-managers",
        Some("deny"),
        &[
            "bun test",
            "bun test test/store.test.ts",
            "bun --cwd apps/workouts test",
            "cd apps/planner && bun --bun test",
            "bun run --bun test",
            "bun --bun run test",
            "bun -b run test",
            "bun run -b test",
            "bun --cwd apps/workouts --bun run test",
            "bun run --cwd apps/workouts --bun test",
            "bun --bun run --cwd apps/workouts build",
        ],
    );
}

#[test]
fn a_wrapped_package_manager_is_denied() {
    expect(
        "package-managers",
        Some("deny"),
        &[
            "NODE_ENV=production npm ci",
            "/run/current-system/sw/bin/npm ci",
            "corepack pnpm install",
            "nix shell nixpkgs#nodejs -c npm ci",
            "nix run nixpkgs#pnpm -- install",
            "bash -lc 'npm ci'",
            "corepack pnpm@9 install",
            "corepack yarn@1.22.0",
            "nix run nixpkgs#pnpm -- migrate",
            "echo $(npm view x) | xargs npm install",
            "sudo -Hu noam pnpm migrate",
            "xargs -0n 1 npm ci",
            "xargs --max-args 1 npm ci",
            "dash -c 'npm ci'",
            "ssh services sh -c 'npm ci'",
            "ssh services ls ';' npm ci",
            "find . -exec ls {} \\; -exec npm ci \\;",
            ">log.txt sudo npm ci",
            "sudo git status && sudo rtk npm ci",
        ],
    );
}

#[test]
fn bun_lookups_and_mentions_of_other_managers_pass() {
    expect(
        "bun",
        None,
        &[
            "bun install",
            "bun install --frozen-lockfile",
            "bun add --exact zod",
            "bun remove zod",
            "bun run build",
            "bun run test",
            "bun --cwd apps/workouts run test",
            "bun run test --bun",
            "bun run test -b",
            "bun run build -- --bun",
            "bun --version",
            "npm audit",
            "npm audit --audit-level high",
            "pnpm audit --prod",
            "npm view react>versions.txt",
            "yarn -v",
            "yarn -h",
            "yarn --help",
            "yarn --version 2>&1",
            "bun run --cwd apps/workouts test",
            "node --test test/a.test.ts",
            "npm view react versions",
            "npm --json view react",
            "npm info zod",
            "npm ls --depth 0",
            "npm outdated",
            "npm --version",
            "npm help install",
            "npm show react version",
            "npm search zod",
            "npm list -g",
            "npm why zod",
            "npm version",
            "npm version --json",
            "npm -v",
            "npm --help",
            "npm install --help",
            "npm audit signatures",
            "npm audit --json --omit=dev",
            "npm --prefix apps/workouts view react",
            "pnpm view x",
            "pnpm info x",
            "pnpm -r list",
            "pnpm -C apps/planner why zod",
            "pnpm --filter planner outdated",
            "pnpm --version",
            "corepack pnpm@9 why zod",
            "nix run nixpkgs#pnpm -- view x",
            "yarn info x",
            "yarn why zod",
            "yarn list --depth=0",
            "yarn outdated",
            "yarn 2>&1 info x",
            "yarn --cwd \"a b\" info x",
            "sudo pnpm view react",
            "ssh services 'npm view react'",
            "sh -c 'pnpm why zod'",
            "find . -name x -exec npm view {} \\;",
            "which npm",
            "command -v pnpm",
            "pnpm -w why x",
            "npm -w app view zod",
            "npm root",
            "npm root -g",
            "npm prefix -g",
            "npm bin",
            "pnpm root",
            "pnpm prefix",
            "pnpm bin -g",
            "npm whoami",
            "npm v react",
            "pnpm store path",
            "pnpm licenses list",
            "pnpm --offline why zod",
            "pnpm --no-color list",
            "npm --silent view zod",
            "pnpm --reporter=silent outdated",
            "yarn --no-color why zod",
            "pnpm view react",
            "pnpm why zod",
            "yarn --version",
            "yarn info react",
            "rg 'npm ci' apps",
            "rg -n 'pnpm install|bun test' docs",
            "echo npm install",
            "git commit --dry-run -m 'chore: replace npm ci with bun install, not bun test'",
            "nix develop -c git commit -m 'docs: x\n\nnpm install is refused'",
            "cat > notes.md <<'EOF'\nnpm ci\nbun test\nEOF",
        ],
    );
}

#[test]
fn a_refused_package_manager_names_the_bun_command() {
    let dir = checkout("reason");
    let event = serde_json::json!({
        "tool_name": "Bash",
        "tool_input": { "command": "npm ci" },
        "cwd": dir,
    });
    let out = Guard::new().run(&["pre-tool-use"], &event.to_string());
    std::fs::remove_dir_all(&dir).unwrap();
    for command in [
        "bun install",
        "bun add --exact",
        "bun run <script>",
        "bun run test",
    ] {
        assert!(out.reason().contains(command), "{}", out.stdout);
    }
}

#[test]
fn a_string_env_splits_into_words_is_read() {
    expect(
        "env-split-deny",
        Some("deny"),
        &[
            "env -S 'sops -d x'",
            "env -S'sops -d x'",
            "env -iS 'sops -d x'",
            "env --split-string='sops -d x'",
            "env --split-string 'sops -d x'",
            "env -S sops -d x",
            "sudo env FOO=1 -S 'sops -d x'",
        ],
    );
    expect(
        "env-split-allow",
        None,
        &[
            "env -S 'sops filestatus x'",
            "env -u S sops filestatus x",
            "env make -S 'sops -d x'",
        ],
    );
}

/// One command per rule, then a harmless one, to be put behind each wrapper.
const WRAPPED: &[(Option<&str>, &str)] = &[
    (Some("deny"), "sops -d secrets/servers.yaml"),
    (Some("ask"), "nixos-rebuild switch"),
    (Some("ask"), "deploy .#services"),
    (Some("deny"), "npm ci"),
    (Some("deny"), "pnpm migrate"),
    (None, "pnpm view x"),
    (None, "ls /etc"),
];

/// `{}` is where the command goes.
const WRAPPERS: &[&str] = &[
    "sudo {}",
    "sudo FOO=1 {}",
    "env {}",
    "env FOO=1 {}",
    "timeout 600 {}",
    "direnv exec systems/services {}",
    "nix develop -c {}",
    "ssh services {}",
    "ssh services '{}'",
    "ssh -q -p 22 services {}",
    "ssh services -t {}",
    "ssh -q services -t '{}'",
    "sh -c '{}'",
    "su -c '{}'",
    "nix-shell -p hello --run '{}'",
    "sudo env FOO=1 {}",
    "sudo timeout 600 {}",
    "nix develop -c sh -c '{}'",
    "ssh services \"sudo sh -c '{}'\"",
    "ssh services 'cd /etc && sudo {}'",
    "sudo su -c 'cd /etc && {}'",
    "sudo -iu root {}",
    "sudo -Hu noam {}",
    "sudo --user noam {}",
    "sudo --user=noam {}",
    "sudo env --unset FOO {}",
    "sudo timeout --signal KILL 5 {}",
    "xargs {}",
    "xargs -0 -n 1 {}",
    "find . -name x -exec {} \\;",
    "find . -type f -execdir {} +",
    "echo \"$({})\"",
    "diff <({}) x",
    "sudo -iu root -- {}",
    "xargs -0n 1 {}",
    "xargs --max-args 1 {}",
    "dash -c '{}'",
    "bash -euo pipefail -c '{}'",
    "rtk proxy sudo {}",
    "sudo ssh services {}",
    "ssh services 'nix develop -c {}'",
    "ssh services 'true & {}'",
    "ssh services '(cd /etc; {})'",
    "ssh services '{ exec {}; }'",
    ">log sudo {}",
    "ssh services sudo bash -c \"'{}'\"",
];

#[test]
fn every_rule_sees_through_every_wrapper() {
    for (i, (decision, command)) in WRAPPED.iter().enumerate() {
        let wrapped: Vec<String> = WRAPPERS.iter().map(|w| w.replace("{}", command)).collect();
        let wrapped: Vec<&str> = wrapped.iter().map(String::as_str).collect();
        expect(&format!("wrapped-{i}"), *decision, &wrapped);
    }
}

#[test]
fn a_heredoc_counts_only_when_a_shell_reads_it() {
    let bodies = [
        "sops -d secrets/servers.yaml",
        "sudo nixos-rebuild switch",
        "deploy .#services",
    ];
    let to = |reader: &str| bodies.map(|b| format!("{reader} <<'EOF'\n{b}\nEOF"));
    let text = to("cat > notes.md");
    expect("heredoc-text", None, &text.each_ref().map(String::as_str));
    let [secrets, activate, deploy] = to("bash");
    expect("heredoc-deny", Some("deny"), &[&secrets]);
    expect("heredoc-ask", Some("ask"), &[&activate, &deploy]);
}

#[test]
fn a_shell_named_behind_sudo_or_direnv_is_read() {
    expect(
        "named-shell-ask",
        Some("ask"),
        &[
            "sudo systemd-run --pty bash -c 'nixos-rebuild switch'",
            r#"ssh h "sudo systemd-run --pty bash -c 'nixos-rebuild switch'""#,
            "ssh h sudo systemd-run --pty bash -c 'nixos-rebuild switch'",
            "sudo nixos-enter --root /mnt -c 'nixos-rebuild boot'",
            "sudo chroot /mnt bash -c 'nixos-rebuild switch'",
            "sudo unshare sh -c 'nixos-rebuild switch'",
            "sudo fish -c 'nixos-rebuild switch'",
            "sudo unshare ksh -ec 'deploy .#services'",
        ],
    );
    expect(
        "named-shell-deny",
        Some("deny"),
        &[
            "sudo docker exec c sh -c 'npm install'",
            "direnv exec . docker compose exec app sh -c 'npm install'",
            "direnv exec . poetry run bash -c 'sops -d x'",
            "sudo docker exec bash bash -c 'npm install'",
        ],
    );
    expect(
        "named-shell-pass",
        None,
        &[
            "sudo rg -c npm /etc",
            "direnv exec . rg -c npm src",
            r#"sudo -u postgres psql -c "npm""#,
            "bash run.sh -c npm",
            "sudo bash run.sh -c npm",
            "sudo nixos-enter --root /mnt -c 'nixos-rebuild build'",
            "sudo docker exec c sh -c 'bun install'",
            "sudo apt install bash",
        ],
    );
}

#[test]
fn a_second_ssh_hop_joins_its_words_too() {
    expect(
        "two-hops",
        Some("ask"),
        &[
            r#"ssh h ssh h2 "'nixos-rebuild switch'""#,
            r#"ssh h ssh h2 'sudo nixos-rebuild switch'"#,
        ],
    );
    expect(
        "two-hops-pass",
        None,
        &[
            r#"ssh h ssh h2 "'nixos-rebuild build'""#,
            r#"ssh h ssh h2 "rg 'nixos-rebuild switch' notes""#,
        ],
    );
}

#[test]
fn an_option_variable_or_env_string_of_assignments_hides_no_script() {
    expect(
        "option-variable",
        Some("deny"),
        &[
            "bash $OPTS -c 'npm install'",
            "sh ${OPTS} -c 'sops -d x'",
            "env -S 'X=1 Y=2' npm install",
        ],
    );
    expect(
        "option-variable-pass",
        None,
        &[
            "bash $HOME/run.sh -c npm",
            "bash $OPTS -c 'bun install'",
            "env -S 'X=1 Y=2' bun install",
        ],
    );
}

#[test]
fn flags_before_a_lookup_keep_it_a_lookup() {
    expect(
        "lookup-flags",
        None,
        &[
            "npm --prefer-offline view react version",
            "pnpm --reporter silent why react",
            "pnpm --color=never ls",
            "npm --color=false ls",
            "yarn --prefer-offline --color=never why react",
        ],
    );
    expect(
        "lookup-flags-deny",
        Some("deny"),
        &[
            "npm --prefer-offline install",
            "pnpm --reporter silent install",
            "pnpm --reporter ls run x",
            "pnpm --color=never add x",
        ],
    );
}
