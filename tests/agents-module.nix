{
  pkgs,
  home-manager,
  agentsHomeModule,
}:

let
  inherit (pkgs) lib;
  mkHome =
    settings:
    home-manager.lib.homeManagerConfiguration {
      inherit pkgs;
      modules = [
        agentsHomeModule
        {
          home = {
            username = "me";
            homeDirectory = "/home/me";
            stateVersion = "25.05";
          };
          homelab.agents = {
            rtk.package = pkgs.rtk;
          }
          // settings;
        }
      ];
    };
  asAgentAuthor = {
    appId = 111;
    keyFile = "/run/secrets/as-agent/author-key";
  };
  asAgentReviewer = {
    appId = "222";
    keyFile = "/run/secrets/as-agent/reviewer-key";
  };
  withAsAgent =
    roles:
    mkHome {
      enable = true;
      asAgent = roles;
    };
  bothApps = withAsAgent {
    author = asAgentAuthor;
    reviewer = asAgentReviewer;
  };
  oneApp = withAsAgent { author = asAgentAuthor; };
  idsWithoutKeys = withAsAgent {
    author.appId = 111;
    reviewer.appId = 222;
  };
  keysWithoutIds = withAsAgent {
    author.keyFile = asAgentAuthor.keyFile;
    reviewer.keyFile = asAgentReviewer.keyFile;
  };
  asAgentConfig =
    configuration:
    if configuration.config.xdg.configFile ? "as-agent/config.json" then
      builtins.fromJSON configuration.config.xdg.configFile."as-agent/config.json".text
    else
      null;
  asAgentWarnings =
    configuration: lib.filter (lib.hasInfix "homelab.agents.asAgent") configuration.config.warnings;
  writtenAuthor = {
    app_id = "111";
    key_file = "/run/secrets/as-agent/author-key";
  };
  files = configuration: builtins.attrNames configuration.config.home.file;
  under = prefix: configuration: lib.filter (lib.hasPrefix prefix) (files configuration);
  disabled = mkHome { enable = false; };
  defaults = mkHome { enable = true; };
  withOwn = mkHome {
    enable = true;
    skills.own.enable = true;
  };
  withOwnExcluded = mkHome {
    enable = true;
    skills.own = {
      enable = true;
      exclude = [
        "file-size"
        "verify-ui"
      ];
    };
  };
  withExtraSkill = mkHome {
    enable = true;
    skills.mattpocock.extra = [ "in-progress/loop-me" ];
  };
  withUnknownSkill = mkHome {
    enable = true;
    skills.mattpocock.extra = [ "in-progress/no-such-skill" ];
  };
  skillFiles =
    configuration: map (lib.removePrefix ".agents/skills/") (under ".agents/skills/" configuration);
  unfinishedSkills = [
    "chief-of-staff"
    "claude-handoff"
    "loop-me"
    "setup-ts-deep-modules"
    "writing-beats"
    "writing-fragments"
    "writing-shape"
  ];
  # unblock-pr runs pr-loop too, without either review skill.
  unblockAlone = mkHome {
    enable = true;
    skills.own = {
      enable = true;
      exclude = [
        "pr-review"
        "address-pr-review"
      ];
    };
  };
  # So do feature-development and quick-change, each without the others that do.
  runsPrLoopAlone =
    name:
    mkHome {
      enable = true;
      skills.own = {
        enable = true;
        exclude = lib.remove name [
          "pr-review"
          "address-pr-review"
          "unblock-pr"
          "feature-development"
          "quick-change"
        ];
      };
    };
  withPlugins = mkHome {
    enable = true;
    plugins.own.enable = true;
  };
  noRtk = mkHome {
    enable = true;
    rtk.enable = false;
  };
  userHook = {
    matcher = "Bash";
    hooks = [
      {
        type = "command";
        command = "user-hook";
      }
    ];
  };
  noGuard = mkHome {
    enable = true;
    guard.enable = false;
  };
  noHooks = mkHome {
    enable = true;
    rtk.enable = false;
    guard.enable = false;
  };
  withUserHook = mkHome {
    enable = true;
    claude.settings.hooks.PreToolUse = [ userHook ];
    guard.secretScan.keyFile = "/run/secrets/gitguardian";
    guard.secretScan.opReference = "op://v/i/f";
    claude.env.NIX_CONFIG = "max-jobs = 1";
    guard.trustedOwners = [
      "me"
      "team"
    ];
  };
  stubPlanner = pkgs.writeShellScriptBin "planner" "exit 0";
  withPlanner = mkHome {
    enable = true;
    planner = {
      enable = true;
      port = 4800;
      package = stubPlanner;
    };
  };
  plannerService = withPlanner.config.systemd.user.services.planner;
  trackingService =
    (mkHome {
      enable = true;
      planner = {
        enable = true;
        githubTokenFile = "/run/secrets/planner/github-token";
        package = stubPlanner;
      };
    }).config.systemd.user.services.planner.Service;
  withScorecard = mkHome {
    enable = true;
    scorecard.enable = true;
    scorecard.notifier = pkgs.writeShellScriptBin "notify-send" ''printf '%s\n' "$@" >>"$NOTIFIED"'';
  };
  scorecardService = withScorecard.config.systemd.user.services.agent-log-scorecard.Service;
  scorecardTimer = withScorecard.config.systemd.user.timers.agent-log-scorecard;
  agentLog = withScorecard.config.homelab.agents.agentLog.package;
  notifier = withScorecard.config.homelab.agents.scorecard.notifier;
  withDailyBrief = mkHome {
    enable = true;
    claude.dailyBriefTask.enable = true;
  };
  noClaude = mkHome {
    enable = true;
    claude.enable = false;
  };
  noNavigation = mkHome {
    enable = true;
    astGrep.enable = false;
    serena.enable = false;
  };
  # Reports what the registered command starts, in place of Serena.
  withStubSerena = mkHome {
    enable = true;
    serena.package = pkgs.writeShellScriptBin "serena" ''
      parent=other
      [ "$PPID" != "$CLAUDE_PID" ] || parent=claude
      printf '%s\n' "$(pwd -P)" "$PWD" "$parent" "$@"
      [ -z "''${GIT_DIR-}" ] || echo "GIT_DIR=$GIT_DIR"
    '';
  };
  serenaPackage = lib.findFirst (
    p: p.name == "serena-with-language-servers"
  ) null defaults.config.home.packages;
  packages = configuration: map (p: p.outPath) configuration.config.home.packages;
  skillEvals = lib.findFirst (p: p.name == "skill-evals") null defaults.config.home.packages;
  installedSkills = map (lib.removePrefix ".agents/skills/") (under ".agents/skills/" defaults);
  # Context budget (ADR 11). Lower these as the text shrinks; raising one is a deliberate choice.
  agentsMdByteLimit = 11000;
  descriptionCharLimit = 600;

  skillSources =
    configuration:
    lib.listToAttrs (
      map (
        path:
        lib.nameValuePair (lib.removePrefix ".agents/skills/" path)
          configuration.config.home.file.${path}.source
      ) (under ".agents/skills/" configuration)
    );
  hostSkills = skillSources withOwn;
  ownSkills = removeAttrs (skillSources withOwn) installedSkills;
  agentSources = lib.listToAttrs (
    map (path: lib.nameValuePair (baseNameOf path) defaults.config.home.file.${path}.source) (
      under ".agents/agents/" defaults
    )
  );

  # Import from derivation: Nix cannot parse YAML, and `nix flake check --no-build` runs no
  # builder-side assertion.
  parseEach =
    emit: files:
    builtins.fromJSON (
      builtins.readFile (
        pkgs.runCommand "frontmatter.json"
          {
            nativeBuildInputs = [
              pkgs.yq-go
              pkgs.jq
            ];
          }
          ''
            set -o pipefail
            {
            ${lib.concatStrings (
              lib.mapAttrsToList (name: file: ''
                ${emit file} | jq -s --arg name ${lib.escapeShellArg name} '{($name): (.[0] // {})}'
              '') files
            )}
            } | jq -s 'add // {} | map_values(. + {descriptionChars: (.description // "" | length)})' > "$out"
          ''
      )
    );
  skillMeta =
    sources:
    parseEach (file: "yq --front-matter=extract -o=json '.' ${file}") (
      lib.mapAttrs (_: source: "${source}/SKILL.md") sources
    );
  hostSkillMeta = skillMeta hostSkills;
  ownSkillMeta = skillMeta ownSkills;
  # Only the `skills:` block: an agent description may hold an unquoted colon, which Claude
  # Code accepts and a YAML parser rejects.
  agentMeta = parseEach (
    file:
    "awk 'NR > 1 && /^---/ { exit } /^skills:/ { p = 1; print; next } p && /^([ \t]|-|#|$)/ { print; next } { p = 0 }' ${file} | yq -o=json '.'"
  ) (lib.mapAttrs (_: source: "${source}") agentSources);

  # Runs the daily brief's activation against a scratch HOME, over each thing a rebuild can
  # find in place. Import from derivation for the same reason as parseEach.
  dailyBrief = builtins.fromJSON (
    builtins.readFile (
      pkgs.runCommand "daily-brief-task.json"
        {
          nativeBuildInputs = [ pkgs.jq ];
          activation =
            lib.replaceStrings [ "/home/me/" ] [ "scratch-home/" ]
              withDailyBrief.config.home.activation.homelabAgentsDailyBriefTask.data;
          passAsFile = [ "activation" ];
        }
        ''
          set -euo pipefail
          run() { "$@"; }
          dir=scratch-home/.claude/scheduled-tasks/daily-pick-up
          task=$dir/SKILL.md
          activate() {
            . "$activationPath"
            test -f "$task"
            test ! -L "$task"
            test "$(stat -c %a "$task")" = 644
          }

          activate
          cp "$task" first
          activate
          cmp first "$task"

          echo "edited in the app" > "$task"
          chmod 400 "$task"
          activate
          cmp first "$task"

          echo "linked" > linked
          chmod 400 linked
          ln -sfn "$PWD/linked" "$task"
          activate
          cmp first "$task"
          test "$(cat linked)" = linked

          test "$(find scratch-home ! -type d)" = "$task"
          jq -Rs '{text: .}' "$task" > "$out"
        ''
    )
  );
  # Runs the settings merge against a scratch HOME. Import from derivation for the same reason as
  # parseEach.
  settingsMerge =
    let
      activate =
        configuration:
        pkgs.writeText "activate-claude-settings" (
          lib.replaceStrings [ "/home/me/" ] [ "scratch-home/" ]
            configuration.config.home.activation.homelabAgentsClaudeSettings.data
        );
    in
    builtins.readFile (
      pkgs.runCommand "claude-settings-merge" { nativeBuildInputs = [ pkgs.jq ]; } ''
        set -euo pipefail
        run() { "$@"; }
        file=scratch-home/.claude/settings.json
        activate() {
          (. "$1") 2> errors
          cat errors >&2
          test ! -s errors
        }
        start_from() {
          mkdir -p scratch-home/.claude
          jq -n "$defs $1" > "$file"
        }
        expect() {
          jq -e "$defs $1" "$file" > /dev/null || { echo "unexpected settings:"; cat "$file"; exit 1; } >&2
        }
        defs='
          def hook($c): {type: "command", command: $c};
          def group($m; $cs): {matcher: $m, hooks: ($cs | map(hook(.)))};
          def rtk: group("Bash"; ["rtk hook claude"]);
          def guard: group("Bash|Read"; ["agent-guard pre-tool-use"]);
          def checkFast: group("Edit|Write|MultiEdit"; ["agent-guard post-tool-use"]);
          def user: group("Bash"; ["user-hook"]);
          def commands($event): [.hooks[$event][].hooks[].command] | sort;
        '

        start_from '{theme: "dark", hooks: {PreToolUse: [rtk, user]}}'
        activate ${activate noRtk}
        expect '.theme == "dark" and commands("PreToolUse") == ["agent-guard pre-tool-use", "user-hook"]'

        start_from '{hooks: {
          PreToolUse: [rtk, guard, user, group("Bash"; ["rtk hook claude", "mine"])],
          PostToolUse: [checkFast],
          Notification: [],
          SessionStart: [{matcher: "startup", hooks: []}]
        }}'
        activate ${activate noHooks}
        expect '.hooks == {
          PreToolUse: [user, group("Bash"; ["mine"])],
          Notification: [],
          SessionStart: [{matcher: "startup", hooks: []}]
        }'

        start_from '{theme: "dark", hooks: {PreToolUse: [rtk, guard], PostToolUse: [checkFast]}}'
        activate ${activate noHooks}
        expect '.theme == "dark" and (has("hooks") | not)'

        start_from '{theme: "dark"}'
        activate ${activate noHooks}
        expect '.theme == "dark" and (has("hooks") | not)'

        start_from '{hooks: {Stop: null, PreToolUse: [rtk, "odd", {hooks: ["odd"]}]}}'
        activate ${activate noHooks}
        expect '.hooks == {Stop: null, PreToolUse: ["odd", {hooks: ["odd"]}]}'

        rm "$file"
        activate ${activate noHooks}
        expect 'has("permissions") and (has("hooks") | not)'

        rm "$file"
        activate ${activate defaults}
        expect 'commands("PreToolUse") == ["agent-guard pre-tool-use", "rtk hook claude"]
          and commands("PostToolUse") == ["agent-guard post-tool-use"]'
        jq -S . "$file" > first
        activate ${activate defaults}
        jq -S . "$file" | diff first -

        # The module's earlier matcher and a hand-merged group both collapse into its own entry.
        start_from '{hooks: {
          PreToolUse: [guard, user, group("Bash"; ["rtk hook claude", "mine"])],
          Stop: [group(""; ["stop-hook"])]
        }}'
        activate ${activate defaults}
        expect 'commands("PreToolUse") == ["agent-guard pre-tool-use", "mine", "rtk hook claude", "user-hook"]
          and commands("PostToolUse") == ["agent-guard post-tool-use"]
          and .hooks.Stop == [group(""; ["stop-hook"])]'

        touch "$out"
      ''
    );

  # What the real hook makes of each command under the generated config; null when it prints
  # nothing, which leaves the command alone. Import from derivation for the same reason as parseEach.
  rtkRewrites = builtins.fromJSON (
    builtins.readFile (
      pkgs.runCommand "rtk-rewrites.json"
        {
          nativeBuildInputs = [
            pkgs.jq
            pkgs.rtk
          ];
          rtkConfig = defaults.config.xdg.configFile."rtk/config.toml".source;
        }
        ''
          set -euo pipefail
          export HOME="$TMPDIR" XDG_CONFIG_HOME="$TMPDIR/rtk-config"
          install -D "$rtkConfig" "$XDG_CONFIG_HOME/rtk/config.toml"
          for command in 'cat a.txt' 'head -5 a.txt' 'tail -5 a.txt' 'git status' 'git status && cat a.txt'; do
            jq -n --arg command "$command" '{tool_name: "Bash", tool_input: {$command}}' \
              | rtk hook claude \
              | jq -s --arg command "$command" '{($command): .[0].hookSpecificOutput.updatedInput.command}'
          done | jq -s add > "$out"
        ''
    )
  );

  # The `---` block: the app owns the schedule and on/off state, so only these keys belong.
  dailyBriefKeys = map (line: builtins.head (lib.splitString ":" line)) (
    lib.splitString "\n" (
      lib.removeSuffix "\n" (builtins.elemAt (lib.splitString "---\n" dailyBrief.text) 1)
    )
  );
  saveStepTitle = "Save the brief";
  pickUp = builtins.readFile "${withOwn.config.home.file.".agents/skills/pick-up".source}/SKILL.md";

  agentsMdBytes = builtins.stringLength (
    builtins.readFile defaults.config.home.file.".agents/AGENTS.md".source
  );
  preloadProblem =
    agent: skill:
    if !(hostSkillMeta ? ${skill}) then
      "agents/${agent} preloads skill ${skill}, which is not installed"
    else if hostSkillMeta.${skill}.disable-model-invocation or false then
      "agents/${agent} preloads skill ${skill}, which is user-invoked only (disable-model-invocation)"
    else
      null;
  budgetProblems =
    lib.optional (agentsMdBytes > agentsMdByteLimit)
      "global/AGENTS.md is ${toString agentsMdBytes} bytes, over the limit of ${toString agentsMdByteLimit} bytes"
    ++ lib.mapAttrsToList (
      name: meta:
      "skill ${name}: description is ${toString meta.descriptionChars} characters, over the limit of ${toString descriptionCharLimit} characters"
    ) (lib.filterAttrs (_: meta: meta.descriptionChars > descriptionCharLimit) ownSkillMeta)
    ++ lib.mapAttrsToList (name: _: "skill ${name}: has no description") (
      lib.filterAttrs (_: meta: meta.descriptionChars == 0) ownSkillMeta
    )
    ++ lib.concatLists (
      lib.mapAttrsToList (
        agent: meta:
        # `skills:` may be a YAML list or a comma-separated string.
        lib.remove null (
          map (preloadProblem agent) (
            lib.concatMap (
              entry: lib.filter (s: s != "") (lib.splitString "," (lib.replaceStrings [ " " ] [ "" ] entry))
            ) (lib.toList (meta.skills or [ ]))
          )
        )
      ) agentMeta
    );
in
assert lib.assertMsg (budgetProblems == [ ]) (
  "agent context budget (ADR 11):\n" + lib.concatStringsSep "\n" budgetProblems
);
assert ownSkillMeta != { };
assert under ".agents/" disabled == [ ];
assert !(disabled.config.home.activation ? homelabAgentsClaudeSettings);
assert lib.elem ".agents/AGENTS.md" (files defaults);
assert lib.elem ".agents/lint-rules" (files defaults);
assert lib.elem ".claude/CLAUDE.md" (files defaults);
assert under ".codex/" defaults == [ ];
assert lib.all (n: lib.elem n installedSkills) [
  "tdd"
  "grilling"
  "wayfinder"
  "eli5"
];
assert !(lib.elem "software-factory" installedSkills);
assert lib.intersectLists unfinishedSkills installedSkills == [ ];
assert lib.subtractLists (skillFiles defaults) (skillFiles withExtraSkill) == [ "loop-me" ];
assert lib.subtractLists (skillFiles withExtraSkill) (skillFiles defaults) == [ ];
assert !(builtins.tryEval (skillFiles withUnknownSkill)).success;
assert !(lib.elem "coding-discipline" installedSkills);
assert lib.elem ".agents/skills/coding-discipline" (files withOwn);
assert lib.elem ".agents/skills/file-size" (files withOwn);
assert lib.elem ".agents/skills/knowledge-routing" (files withOwn);
assert lib.elem ".agents/skills/verify-ui" (files withOwn);
assert !(lib.elem ".agents/skills/file-size" (files withOwnExcluded));
assert !(lib.elem ".agents/skills/verify-ui" (files withOwnExcluded));
assert lib.elem ".agents/skills/feature-development" (files withOwnExcluded);
assert lib.elem ".agents/skills/tdd" (files withOwnExcluded);
assert
  map (lib.removePrefix ".claude/skills/") (under ".claude/skills/" defaults) == installedSkills;
assert under ".agents/agents/" defaults != [ ];
assert !(lib.elem ".agents/plugins" (files defaults));
assert lib.elem ".agents/plugins" (files withPlugins);
assert builtins.pathExists (
  withPlugins.config.home.file.".agents/plugins".source + "/cache-clock/.claude-plugin/plugin.json"
);
assert builtins.pathExists (
  withPlugins.config.home.file.".agents/plugins".source + "/planner-wake/.claude-plugin/plugin.json"
);
assert defaults.config.home.activation ? homelabAgentsClaudeSettings;
assert lib.elem pkgs.rtk.outPath (packages defaults);
assert !(lib.elem pkgs.rtk.outPath (packages noRtk));
assert !(noRtk.config.xdg.configFile ? "rtk/config.toml");
assert lib.elem defaults.config.homelab.agents.guard.package.outPath (packages defaults);
assert !(lib.elem noGuard.config.homelab.agents.guard.package.outPath (packages noGuard));
# agent-log goes wherever the pick-up skill, which runs it, is installed.
assert lib.elem withOwn.config.homelab.agents.agentLog.package.outPath (packages withOwn);
assert !(lib.elem defaults.config.homelab.agents.agentLog.package.outPath (packages defaults));
# pr-loop goes wherever a skill that runs it is installed.
assert !(lib.elem ".agents/skills/pr-review" (files unblockAlone));
assert lib.elem ".agents/skills/unblock-pr" (files unblockAlone);
assert lib.elem unblockAlone.config.homelab.agents.prLoop.package.outPath (packages unblockAlone);
assert !(lib.elem defaults.config.homelab.agents.prLoop.package.outPath (packages defaults));
assert lib.all
  (
    name:
    let
      alone = runsPrLoopAlone name;
    in
    lib.elem ".agents/skills/${name}" (files alone)
    && lib.elem alone.config.homelab.agents.prLoop.package.outPath (packages alone)
  )
  [
    "feature-development"
    "quick-change"
  ];
# as-agent is installed with the setup. A role reaches its config only when fully set, and with
# none set there is no file, which as-agent reads as "no Apps".
assert lib.elem defaults.config.homelab.agents.asAgent.package.outPath (packages defaults);
assert asAgentConfig defaults == null;
assert asAgentWarnings defaults == [ ];
assert
  asAgentConfig bothApps == {
    author = writtenAuthor;
    reviewer = {
      app_id = "222";
      key_file = "/run/secrets/as-agent/reviewer-key";
    };
  };
assert asAgentWarnings bothApps == [ ];
assert asAgentConfig oneApp == { author = writtenAuthor; };
assert asAgentWarnings oneApp == [ ];
assert asAgentConfig idsWithoutKeys == null;
assert builtins.length (asAgentWarnings idsWithoutKeys) == 2;
assert asAgentConfig keysWithoutIds == null;
assert builtins.length (asAgentWarnings keysWithoutIds) == 2;
assert defaults.config.xdg.configFile."agent-guard/trusted-owners".text == "";
assert withUserHook.config.xdg.configFile."agent-guard/trusted-owners".text == "me\nteam\n";
# The done gate rides on the developer and debugger frontmatter; read-only agents carry no hooks.
assert
  let
    agentFile = n: builtins.readFile defaults.config.home.file.".agents/agents/${n}.md".source;
    gated = n: lib.hasInfix "command: agent-guard subagent-stop" (agentFile n);
  in
  gated "developer"
  && gated "debugger"
  && lib.all (n: !(lib.hasInfix "hooks:" (agentFile n))) [
    "reviewer"
    "scout"
    "researcher"
    "secretary"
    "inbox-reader"
  ];
assert settingsMerge == "";
assert
  rtkRewrites == {
    "cat a.txt" = null;
    "head -5 a.txt" = null;
    "tail -5 a.txt" = null;
    "git status" = "rtk git status";
    "git status && cat a.txt" = "rtk git status && cat a.txt";
  };
assert !(defaults.config.home.activation ? homelabAgentsDailyBriefTask);
assert under ".claude/scheduled-tasks" defaults == [ ];
assert under ".claude/scheduled-tasks" withDailyBrief == [ ];
assert
  dailyBriefKeys == [
    "name"
    "description"
  ];
assert lib.hasInfix "name: daily-pick-up\n" dailyBrief.text;
assert lib.hasInfix "subagent_type `secretary`" dailyBrief.text;
assert lib.hasInfix "\"${saveStepTitle}\" step" dailyBrief.text;
assert
  builtins.match ".*[Ss]tep [0-9].*" (lib.replaceStrings [ "\n" ] [ " " ] dailyBrief.text) == null;
# Renaming pick-up's save step must fail here, not leave the task naming a step that is gone.
assert builtins.match ".*\n## [0-9]+\\. ${saveStepTitle}\n.*" pickUp != null;
assert lib.elem pkgs.ast-grep.outPath (packages defaults);
# Planning dropped OpenSpec: the CLI is no longer installed.
assert !(lib.elem pkgs.openspec.outPath (packages defaults));
assert !(defaults.config.home.sessionVariables ? OPENSPEC_TELEMETRY);
assert !(lib.elem pkgs.ast-grep.outPath (packages noNavigation));
assert serenaPackage != null;
assert skillEvals != null;
assert lib.findFirst (p: p.name == "skill-evals") null disabled.config.home.packages == null;
assert !(defaults.config.systemd.user.services ? planner);
assert lib.elem withPlanner.config.homelab.agents.planner.package.outPath (packages withPlanner);
assert
  plannerService.Service.ExecStart
  == [ "${lib.getExe withPlanner.config.homelab.agents.planner.package} serve --port 4800" ];
assert plannerService.Install.WantedBy == [ "default.target" ];
assert !(plannerService.Service ? LoadCredential);
assert plannerService.Service.RestartSec == 5;
assert trackingService.LoadCredential == "github-token:/run/secrets/planner/github-token";
assert trackingService.SetCredential == "github-token:\\n";
assert lib.hasSuffix " --github-token-file %d/github-token" (
  builtins.head trackingService.ExecStart
);
assert withPlanner.config.home.sessionVariables.PLANNER_PORT == "4800";
assert !(withPlanner.config.home.sessionVariables ? PLANNER_PUBLIC_URL);
assert !(defaults.config.systemd.user.services ? agent-log-scorecard);
assert !(defaults.config.systemd.user.timers ? agent-log-scorecard);
assert lib.elem agentLog.outPath (packages withScorecard);
assert scorecardTimer.Timer.OnCalendar == "Mon *-*-* 09:00:00";
assert scorecardTimer.Timer.Persistent;
assert scorecardTimer.Install.WantedBy == [ "timers.target" ];
assert
  scorecardService.ExecStart
  == [ "${lib.getExe agentLog} scorecard update --notify ${notifier}/bin/notify-send" ];
assert lib.elem ".serena/" defaults.config.programs.git.ignores;
assert lib.elem ".scratch/" defaults.config.programs.git.ignores;
assert lib.elem ".scratch/" noNavigation.config.programs.git.ignores;
assert lib.elem ".cache_ggshield" defaults.config.programs.git.ignores;
assert !(lib.elem ".cache_ggshield" noGuard.config.programs.git.ignores);
assert !(lib.elem ".serena/" noNavigation.config.programs.git.ignores);
assert defaults.config.home.activation ? homelabAgentsClaudeMcp;
assert !(noNavigation.config.home.activation ? homelabAgentsClaudeMcp);
assert !(noClaude.config.home.activation ? homelabAgentsClaudeMcp);
assert
  lib.findFirst (p: p.name == "serena-with-language-servers") null noNavigation.config.home.packages
  == null;
pkgs.runCommand "agents-module"
  {
    nativeBuildInputs = [
      pkgs.git
      pkgs.jq
    ];
    serenaActivation = withStubSerena.config.home.activation.homelabAgentsClaudeMcp.data;
    # Interpolated so the generated settings file is a build input.
    activation = withUserHook.config.home.activation.homelabAgentsClaudeSettings.data;
    passAsFile = [
      "activation"
      "serenaActivation"
    ];
    unreported = toString scorecardService.ExecStopPost;
  }
  ''
    set -E
    trap 'echo "failed at line $LINENO: $BASH_COMMAND" >&2' ERR
    settings="$(grep -o '/nix/store/[a-z0-9]*-claude-settings.json' "$activationPath")"
    jq -e '[.hooks.PreToolUse[].hooks[].command] == ["user-hook", "rtk hook claude", "agent-guard pre-tool-use"]' "$settings"
    jq -e '.hooks.PreToolUse[] | select(.hooks[0].command == "agent-guard pre-tool-use") | .matcher | test("Bash") and test("Read") and test("Write") and test("Edit") and test("Grep") and test("Glob") and test("get_thread")' "$settings"
    # Claude Code has to start the guard for every Serena tool that returns code, and for the edits.
    jq -e '.hooks.PreToolUse[] | select(.hooks[0].command == "agent-guard pre-tool-use") | .matcher as $matcher
      | "get_symbols_overview find_symbol find_referencing_symbols find_implementations find_declaration get_diagnostics_for_file get_diagnostics_for_symbol read_file list_dir find_file search_for_pattern replace_in_files replace_symbol_body"
      | split(" ") | all("mcp__serena__\(.)" | test("^(\($matcher))$"))' "$settings"
    jq -e '.hooks.PostToolUse == [{matcher: "Edit|Write|MultiEdit", hooks: [{type: "command", command: "agent-guard post-tool-use"}]}]' "$settings"
    jq -e '.env == {AGENT_GUARD_KEY_FILE: "/run/secrets/gitguardian", AGENT_GUARD_OP_REF: "op://v/i/f", NIX_CONFIG: "max-jobs = 1"}' "$settings"
    export NOTIFIED="$PWD/notified"
    # The program's own exit statuses are its own to report; a timeout and a failed start are not.
    for status in 0 1; do EXIT_STATUS=$status "$unreported"; done
    test ! -e "$NOTIFIED"
    for status in TERM 203; do
      EXIT_STATUS=$status "$unreported"
      grep -qx 'PR scorecard failed' "$NOTIFIED"
      rm "$NOTIFIED"
    done

    # An empty PATH: node and git must come from the command itself.
    skill_evals() { env -i PATH=/var/empty HOME="$TMPDIR" ${lib.getExe skillEvals} "$@"; }
    ${lib.getExe pkgs.git} init -q "$TMPDIR/repo"
    cd "$TMPDIR/repo"
    mkdir -p .agents/skills/demo/evals
    cases=.agents/skills/demo/evals/evals.json
    echo '{"evals":[{"id":1,"name":"n","prompt":"p","scenario":"s","expected_output":"e"}]}' > "$cases"
    skill_evals validate
    echo '{"evals":[{"id":1,"name":"n","prompt":"p","expected_output":"e"}]}' > "$cases"
    status=0
    skill_evals validate 2> errors || status=$?
    cat errors
    [ "$status" = 4 ]
    grep -F 'case 1: needs exactly one of scenario or fixture' errors

    # A session finds the caller's own node and git ahead of the command's.
    echo '{"evals":[{"id":1,"name":"n","prompt":"p","scenario":"s","expected_output":"e"}]}' > "$cases"
    mkdir -p "$TMPDIR/own" "$TMPDIR/.agents"
    touch AGENTS.md "$TMPDIR/.agents/AGENTS.md"
    printf '#!%s\ncommand -v node git > "$HOME/found"\n' ${pkgs.runtimeShell} > "$TMPDIR/own/claude"
    chmod +x "$TMPDIR/own/claude"
    ln -s ${lib.getExe pkgs.nodejs} "$TMPDIR/own/node"
    ln -s ${lib.getExe pkgs.git} "$TMPDIR/own/git"
    env -i PATH="$TMPDIR/own" HOME="$TMPDIR" ${lib.getExe skillEvals} run "$TMPDIR/out" demo
    printf '%s\n' "$TMPDIR/own/node" "$TMPDIR/own/git" | diff - "$TMPDIR/found"
    server="$(grep -o '/nix/store/[a-z0-9]*-claude-serena-server.json' "$serenaActivationPath")"
    bash ${./serena-start.sh} "$server"
    touch "$out"
  ''
