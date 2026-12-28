{
  mattpocockSkills,
  eli5Src,
  serenaPackages,
}:
{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.homelab.agents;
  homeDir = config.home.homeDirectory;
  link = path: config.lib.file.mkOutOfStoreSymlink "${homeDir}/${path}";

  # Directories holding a SKILL.md, keyed by directory name. Stops descending at a skill,
  # so a skill's own fixtures and references are never mistaken for skills.
  findSkills =
    dir:
    lib.concatMapAttrs (
      name: type:
      let
        path = dir + "/${name}";
      in
      if type != "directory" then
        { }
      else if builtins.pathExists (path + "/SKILL.md") then
        { ${name} = path; }
      else
        findSkills path
    ) (builtins.readDir dir);

  extraSkills = lib.listToAttrs (
    map (
      entry:
      let
        path = "${mattpocockSkills}/skills/${entry}";
      in
      if builtins.pathExists "${path}/SKILL.md" then
        lib.nameValuePair (baseNameOf entry) path
      else
        throw "homelab.agents.skills.mattpocock.extra: no skill at skills/${entry} in the pinned mattpocock/skills"
    ) cfg.skills.mattpocock.extra
  );

  skillSets =
    lib.optional cfg.skills.own.enable (removeAttrs (findSkills ./skills) cfg.skills.own.exclude)
    ++ lib.optional cfg.skills.mattpocock.enable (
      removeAttrs (lib.concatMapAttrs (_: findSkills) (
        lib.genAttrs cfg.skills.mattpocock.categories (category: "${mattpocockSkills}/skills/${category}")
      )) cfg.skills.mattpocock.exclude
      // extraSkills
    )
    ++ lib.optional cfg.skills.eli5.enable { eli5 = "${eli5Src}/skills/eli5"; };

  skillNames = lib.concatMap builtins.attrNames skillSets;
  duplicateSkills = lib.unique (lib.filter (n: lib.count (m: m == n) skillNames > 1) skillNames);
  installedSkills = lib.foldl' (acc: set: acc // set) { } skillSets;
  skills =
    installedSkills
    // lib.optionalAttrs (cfg.skills.mattpocock.enable && installedSkills ? wizard) {
      wizard = patchedWizard installedSkills.wizard;
    };

  # A wizard committed to a repo that runs shellcheck must pass it, and its library is not to be
  # hand-edited. --replace-fail stops the build once upstream changes these lines.
  patchedWizard =
    src:
    pkgs.runCommand "wizard-skill" { } ''
      cp -r --no-preserve=mode ${src} $out
      substituteInPlace $out/template.sh \
        --replace-fail '$e[Enter' "\''${e}[Enter" \
        --replace-fail 'set -euo pipefail' '# shellcheck disable=SC2329 # helper library kept whole; not every wizard calls every helper
      set -euo pipefail'
    '';

  subagents = lib.optionalAttrs cfg.subagents.enable (
    lib.filterAttrs (name: type: type == "regular" && lib.hasSuffix ".md" name) (
      builtins.readDir ./agents
    )
  );

  # Bare `rtk` (the same command `rtk init -g` writes) keeps the command stable across package
  # updates. The settings merge finds the module's hooks by their commands.
  rtkHook = {
    matcher = "Bash";
    hooks = [
      {
        type = "command";
        command = "rtk hook claude";
      }
    ];
  };
  # Bare, constant command name, like rtk's: the settings merge would not recognise, and so never
  # remove, one left behind with an older store path or inlined option value. The key file path
  # and the 1Password reference travel in the settings `env` instead, where a changed value
  # overwrites its key.
  # The mail/calendar read tools are matched by suffix because the MCP server prefix is
  # account-specific. Write and Edit are matched to keep agents off the planner's click records.
  # Every Serena tool is matched, so the guard alone lists which may run from another checkout.
  guardHook = {
    matcher = "Bash|Read|Grep|Glob|Write|Edit|MultiEdit|mcp__.*__(search_threads|get_thread|get_message|list_labels|list_calendars|list_events|get_event|search_events)|mcp__serena__.*";
    hooks = [
      {
        type = "command";
        command = "agent-guard pre-tool-use";
      }
    ];
  };
  # After an edit, the guard runs the repo's bin/check-fast and returns findings to the agent.
  # Bare command for the same reason as guardHook; the trusted owners live in a config file.
  checkFastHook = {
    matcher = "Edit|Write|MultiEdit";
    hooks = [
      {
        type = "command";
        command = "agent-guard post-tool-use";
      }
    ];
  };
  ownedHookCommands = lib.concatMap (group: map (hook: hook.command) group.hooks) [
    rtkHook
    guardHook
    checkFastHook
  ];
  # Claude Code registers a directory marketplace named in settings, and installs
  # what enabledPlugins names, at the next session start; its plugins load in place.
  marketplace = lib.importJSON ./plugins/.claude-plugin/marketplace.json;
  pluginSettings = {
    extraKnownMarketplaces.${marketplace.name}.source = {
      source = "directory";
      path = "${homeDir}/.agents/plugins";
    };
    enabledPlugins = lib.listToAttrs (
      map (p: lib.nameValuePair "${p.name}@${marketplace.name}" true) marketplace.plugins
    );
  };

  managedSettings = [
    cfg.claude.settings
    { inherit (cfg.claude) env; }
    (lib.optionalAttrs cfg.rtk.enable { hooks.PreToolUse = [ rtkHook ]; })
    (lib.optionalAttrs cfg.guard.enable {
      hooks.PreToolUse = [ guardHook ];
      hooks.PostToolUse = [ checkFastHook ];
    })
    (lib.optionalAttrs (cfg.guard.enable && cfg.guard.secretScan.keyFile != null) {
      env.AGENT_GUARD_KEY_FILE = cfg.guard.secretScan.keyFile;
    })
    (lib.optionalAttrs (cfg.guard.enable && cfg.guard.secretScan.opReference != null) {
      env.AGENT_GUARD_OP_REF = cfg.guard.secretScan.opReference;
    })
    (lib.optionalAttrs cfg.plugins.own.enable pluginSettings)
  ];
  # recursiveUpdate replaces a list, so each hooks.<event> list is concatenated by hand.
  hookEvents = lib.unique (lib.concatMap (s: builtins.attrNames (s.hooks or { })) managedSettings);
  claudeSettings =
    lib.foldl' lib.recursiveUpdate { } managedSettings
    // lib.optionalAttrs (hookEvents != [ ]) {
      hooks = lib.genAttrs hookEvents (event: lib.concatMap (s: s.hooks.${event} or [ ]) managedSettings);
    };
  settingsFile = (pkgs.formats.json { }).generate "claude-settings.json" claudeSettings;

  # The eval runner on a project's own skills (docs/adr/0012).
  skillEvals = import ./evals/package.nix { inherit pkgs; };

  # Serena resolves most language servers from PATH (TypeScript installs itself through
  # npm), and its own downloads do not run on NixOS. Suffixed, so a project dev shell wins.
  serena = pkgs.symlinkJoin {
    name = "serena-with-language-servers";
    paths = [ cfg.serena.package ];
    nativeBuildInputs = [ pkgs.makeWrapper ];
    postBuild = "wrapProgram $out/bin/serena --suffix PATH : ${lib.makeBinPath cfg.serena.languageServers}";
  };
  # Only Claude's registration goes through it: `serena` on PATH keeps the caller's directory.
  serenaStart = import ./serena-start/package.nix { inherit pkgs; };
  serenaServer = {
    type = "stdio";
    command = lib.getExe serenaStart;
    args = [
      (lib.getExe' serena "serena")
      "start-mcp-server"
      "--context"
      "claude-code"
      "--project-from-cwd"
      # The default REPL interface exposes one Python-executing tool instead of
      # find_symbol and friends, which AGENTS.md and the subagents rely on.
      "--agent-interface"
      "tools"
      "--open-web-dashboard"
      "false"
    ];
  };
  serenaServerFile = (pkgs.formats.json { }).generate "claude-serena-server.json" serenaServer;

  notifySend = lib.getExe' cfg.scorecard.notifier "notify-send";
  # The program reports its own exit 0 and 1. Anything else (a crash, a kill, a timeout, a
  # binary that does not start) leaves it no way to.
  scorecardUnreported = pkgs.writeShellScript "agent-log-scorecard-unreported" ''
    case "$EXIT_STATUS" in
      0 | 1) ;;
      *) ${notifySend} --app-name=agent-log --urgency=critical -- "PR scorecard failed" \
        "the run did not finish; see journalctl --user -u agent-log-scorecard" ;;
    esac
  '';

  asAgentRoles = {
    inherit (cfg.asAgent) author reviewer;
  };
  # as-agent refuses a role with a missing field, so a half-set one is left out.
  asAgentApps = lib.mapAttrs (_: role: {
    app_id = role.appId;
    key_file = role.keyFile;
  }) (lib.filterAttrs (_: role: role.appId != null && role.keyFile != null) asAgentRoles);
  asAgentHalfSet = lib.filterAttrs (
    _: role: (role.appId == null) != (role.keyFile == null)
  ) asAgentRoles;

  asAgentRoleOptions = role: {
    appId = lib.mkOption {
      type = lib.types.nullOr (
        lib.types.coercedTo lib.types.ints.positive toString (lib.types.strMatching "[A-Za-z0-9.]+")
      );
      default = null;
      example = "1234567";
      description = "App ID of the ${role} GitHub App, from the App's settings page.";
    };
    keyFile = lib.mkOption {
      # A string, never a path: a path literal would copy the key into the Nix store.
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "/run/secrets/as-agent/${role}-key";
      description = ''
        File holding the ${role} App's private key (PEM), read at run time. The role is
        configured only when this and `appId` are both set.
      '';
    };
  };

  linkEach =
    prefix: target: names:
    lib.listToAttrs (
      map (n: lib.nameValuePair "${prefix}/${n}" { source = link "${target}/${n}"; }) names
    );
in
{
  # OpenSpec was dropped from planning: specs are scratch files, ADRs and the glossary the record.
  imports = [
    (lib.mkRemovedOptionModule [
      "homelab"
      "agents"
      "openspec"
      "enable"
    ] "Planning no longer uses OpenSpec.")
    (lib.mkRemovedOptionModule [
      "homelab"
      "agents"
      "openspec"
      "package"
    ] "Planning no longer uses OpenSpec.")
  ];

  options.homelab.agents = {
    enable = lib.mkEnableOption "the shared agent setup (global AGENTS.md, skills, subagents, harness settings)";

    skills = {
      own.enable = lib.mkOption {
        type = lib.types.bool;
        default = false;
        description = "Install the hand-authored skills from skills.";
      };
      own.exclude = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        default = [ ];
        description = "Hand-authored skill names to leave out; the directories stay in the repo.";
      };
      mattpocock = {
        enable = lib.mkOption {
          type = lib.types.bool;
          default = true;
          description = "Install the pinned mattpocock/skills set.";
        };
        categories = lib.mkOption {
          type = lib.types.listOf lib.types.str;
          default = [
            "engineering"
            "productivity"
            "misc"
          ];
          description = "Upstream skills/<category> directories to install from.";
        };
        exclude = lib.mkOption {
          type = lib.types.listOf lib.types.str;
          # Its SKILL.md frontmatter fails to parse upstream; this covers adding in-progress to categories.
          default = [ "software-factory" ];
          description = "Skill names to leave out of the categories.";
        };
        extra = lib.mkOption {
          type = lib.types.listOf lib.types.str;
          default = [ ];
          example = [ "in-progress/loop-me" ];
          description = "Single skills to add, as <category>/<name>, whatever categories and exclude say.";
        };
      };
      eli5.enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Install the pinned DreambigOu/ELI5 skill.";
      };
    };

    plugins.own.enable = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Install the Claude Code plugins from plugins as the `homelab` marketplace and enable them.";
    };

    subagents.enable = lib.mkOption {
      type = lib.types.bool;
      default = true;
      description = "Install the Claude Code subagent definitions from agents.";
    };

    claude = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Link the setup into Claude Code (~/.claude).";
      };
      dailyBriefTask.enable = lib.mkEnableOption ''
        the instructions of the `daily-pick-up` scheduled task, copied on activation to
        ~/.claude/scheduled-tasks/daily-pick-up/SKILL.md as a writable file. Prompt edits made
        in the app are overwritten at the next rebuild. The schedule and the on/off state stay
        with the app'';
      env = lib.mkOption {
        type = lib.types.attrsOf lib.types.str;
        default = { };
        example = {
          NIX_CONFIG = "max-jobs = 2";
        };
        description = ''
          Environment variables for Claude Code sessions and every command they run. Separate
          from `claude.settings`, where setting one key would drop that option's defaults.
        '';
      };
      settings = lib.mkOption {
        inherit (pkgs.formats.json { }) type;
        default = {
          outputStyle = "Concise";
          promptSuggestionEnabled = false;
          disableArtifact = true;
          disableWorkflows = true;
          disableBundledSkills = true;
          permissions.deny = [
            "DesignSync"
            "NotebookEdit"
            "SendMessage"
            "PushNotification"
            "RemoteTrigger"
            "ReportFindings"
            "ScheduleWakeup"
            "CronCreate"
            "CronDelete"
            "CronList"
            "EnterPlanMode"
            "ExitPlanMode"
            "AskUserQuestion"
          ];
        };
        description = ''
          Keys merged into ~/.claude/settings.json on activation. The file stays writable so
          Claude Code can keep its own keys; these keys win, and permissions.deny and each
          hooks.<event> list are unioned with what the file has, except that the module's own
          hooks go when their option is off. Within the module, each
          hooks.<event> list here is concatenated with the entries rtk and other options add,
          so a PreToolUse hook set here sits next to rtk's.
        '';
      };
    };

    rtk = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Install rtk with its config file and register its PreToolUse hook in Claude Code.";
      };
      package = lib.mkPackageOption pkgs "rtk" { };
    };

    guard = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = ''
          Install `agent-guard` and register it as a PreToolUse hook in Claude Code. It denies
          tool calls that break the rules in AGENTS.md and logs each refusal. Best effort,
          not a sandbox.
        '';
      };
      package = lib.mkOption {
        type = lib.types.package;
        default = import ./guard/package.nix { inherit pkgs; };
        defaultText = lib.literalMD "`guard/package.nix`";
        description = "The agent-guard package.";
      };
      trustedOwners = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        default = [ ];
        example = [ "octocat" ];
        description = ''
          GitHub owners whose repos may run their own `bin/check-fast` after every Edit, Write
          or MultiEdit. The guard matches the owner of the repo's `origin` remote against this
          list; with it empty the after-edit hook never runs a repo script. Deliberately set
          here and never in a repo, so a cloned repo cannot opt itself in.
        '';
      };
      secretScan.keyFile = lib.mkOption {
        # A string, never a path: a path literal would copy the key into the Nix store.
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "/run/secrets/gitguardian-api-key";
        description = ''
          File the guard reads the ggshield API key from when `GITGUARDIAN_API_KEY` is not
          set, before `opReference`. A missing, unreadable or empty file logs a `warn` line.
        '';
      };
      secretScan.opReference = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "op://Private/GitGuardian/api-key";
        description = ''
          1Password reference the guard reads with `op read` for the ggshield API key when
          neither `GITGUARDIAN_API_KEY` nor `keyFile` gives one. The guard scans what an agent
          is about to commit and denies on a secret; with no key, a missing `ggshield`, a
          timeout or any scanner error, the commit proceeds and a `warn` line is logged.
        '';
      };
    };

    astGrep = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Install ast-grep for structural code search.";
      };
      package = lib.mkPackageOption pkgs "ast-grep" { };
    };

    serena = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Install Serena and register it as the `serena` MCP server in Claude Code.";
      };
      package = lib.mkOption {
        type = lib.types.package;
        default = serenaPackages.${pkgs.stdenv.hostPlatform.system}.default;
        defaultText = lib.literalMD "the pinned `oraios/serena` flake's package";
        description = "The Serena package.";
      };
      languageServers = lib.mkOption {
        type = lib.types.listOf lib.types.package;
        default = with pkgs; [
          nodejs
          nixd
          rust-analyzer
        ];
        defaultText = lib.literalExpression "with pkgs; [ nodejs nixd rust-analyzer ]";
        description = ''
          Put on Serena's PATH, after the caller's. nodejs lets Serena install the TypeScript
          language server itself; add a server for any other language you work in.
        '';
      };
    };

    agentLog.package = lib.mkOption {
      type = lib.types.package;
      default = import ./log/package.nix { inherit pkgs; };
      defaultText = lib.literalMD "`log/package.nix`";
      description = "The agent-log package, installed with the pick-up skill, which runs it.";
    };

    prLoop.package = lib.mkOption {
      type = lib.types.package;
      default = import ./pr-loop/package.nix { inherit pkgs; };
      defaultText = lib.literalMD "`pr-loop/package.nix`";
      description = "The pr-loop package, installed with the skills that run it: pr-review, address-pr-review, unblock-pr, feature-development and quick-change.";
    };

    asAgent = {
      package = lib.mkOption {
        type = lib.types.package;
        default = import ./as-agent/package.nix { inherit pkgs; };
        defaultText = lib.literalMD "`as-agent/package.nix`";
        description = ''
          The as-agent package, which runs `gh` or `git` as one of the two agent GitHub Apps.
          Without a configured App it runs them as the user. Setup: `docs/github-apps.md`.
        '';
      };
      author = asAgentRoleOptions "author";
      reviewer = asAgentRoleOptions "reviewer";
    };

    scorecard = {
      enable = lib.mkEnableOption ''
        the weekly PR scorecard: a user timer that runs `agent-log scorecard update` on Mondays
        at 9:00, or at the next start when that was missed, and notifies how it went
        (Linux, systemd user timer)'';
      notifier = lib.mkPackageOption pkgs "libnotify" { };
    };

    planner = {
      enable = lib.mkEnableOption ''
        the local planner: `planner` and a user service serving plans (on 127.0.0.1 unless
        `listenAddress` says otherwise), where
        planning sessions show grilling rounds and specs and the user answers,
        approves or asks for changes (Linux, systemd user service)'';
      package = lib.mkOption {
        type = lib.types.package;
        description = "The planner package. It has no default: this repo does not ship the planner.";
      };
      port = lib.mkOption {
        type = lib.types.port;
        default = 4791;
        description = "Port the planner serves on.";
      };
      listenAddress = lib.mkOption {
        type = lib.types.str;
        default = "127.0.0.1";
        example = "0.0.0.0";
        description = ''
          Address the planner binds. Anything wider than loopback relies on the host
          firewall to decide who reaches it; this module cannot open a NixOS firewall port.
        '';
      };
      allowedHosts = lib.mkOption {
        type = lib.types.listOf lib.types.str;
        default = [ ];
        example = [ "planner.example.com" ];
        description = "Host names a TLS reverse proxy serves the planner under.";
      };
      githubTokenFile = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "/run/secrets/planner/github-token";
        description = ''
          File holding a read-only GitHub token, handed to the service as a systemd
          credential; with it the planner notices merges and deployments. A runtime path,
          never a store path. While the file is missing or empty, tracking stays off. It is
          copied when the service starts, so restart `planner` after renewing it.
        '';
      };
    };
  };

  config = lib.mkIf cfg.enable (
    lib.mkMerge [
      (lib.mkIf cfg.planner.enable {
        home.packages = [ cfg.planner.package ];
        # `planner url` prints addresses on the port the service listens on;
        # `planner link` prints the proxied name when there is one.
        home.sessionVariables = {
          PLANNER_PORT = toString cfg.planner.port;
        }
        // lib.optionalAttrs (cfg.planner.allowedHosts != [ ]) {
          PLANNER_PUBLIC_URL = "https://${builtins.head cfg.planner.allowedHosts}";
        };
        systemd.user.services.planner = {
          Unit.Description = "Local planner (plans on ${cfg.planner.listenAddress}:${toString cfg.planner.port})";
          Service = {
            ExecStart =
              "${lib.getExe cfg.planner.package} serve --port ${toString cfg.planner.port}"
              + lib.optionalString (
                cfg.planner.listenAddress != "127.0.0.1"
              ) " --listen ${cfg.planner.listenAddress}"
              + lib.optionalString (
                cfg.planner.allowedHosts != [ ]
              ) " --allowed-hosts ${lib.concatStringsSep "," cfg.planner.allowedHosts}"
              + lib.optionalString (cfg.planner.githubTokenFile != null) " --github-token-file %d/github-token";
            Restart = "on-failure";
            # At systemd's default pace a short problem spends the start limit, and a planner that
            # stays down refuses every agent push.
            RestartSec = 5;
          }
          // lib.optionalAttrs (cfg.planner.githubTokenFile != null) {
            LoadCredential = "github-token:${cfg.planner.githubTokenFile}";
            # The fallback when the file is missing: without one the unit fails to start. systemd
            # ignores an empty value, so it is a newline, which the planner reads as no token.
            SetCredential = "github-token:\\n";
          };
          Install.WantedBy = [ "default.target" ];
        };
      })

      (lib.mkIf cfg.scorecard.enable {
        assertions = [
          {
            assertion = pkgs.stdenv.hostPlatform.isLinux;
            message = "homelab.agents.scorecard: the timer is a systemd user timer, so Linux only";
          }
        ];
        home.packages = [ cfg.agentLog.package ];
        systemd.user.services.agent-log-scorecard = {
          Unit.Description = "Refresh the weekly PR scorecard";
          Service = {
            Type = "oneshot";
            # A catch-up run can start before the network does. A user unit cannot order
            # itself after network-online.target, and a failed wait still runs the update.
            ExecStartPre = "-${lib.getExe' pkgs.networkmanager "nm-online"} --quiet --timeout=120";
            ExecStart = "${lib.getExe cfg.agentLog.package} scorecard update --notify ${notifySend}";
            ExecStopPost = "${scorecardUnreported}";
            # A oneshot has no timeout of its own, and a hung one blocks every later run.
            TimeoutStartSec = "30min";
          };
        };
        systemd.user.timers.agent-log-scorecard = {
          Unit.Description = "Refresh the PR scorecard every Monday";
          Timer = {
            OnCalendar = "Mon *-*-* 09:00:00";
            Persistent = true;
          };
          Install.WantedBy = [ "timers.target" ];
        };
      })

      {
        assertions = [
          {
            assertion = duplicateSkills == [ ];
            message = "homelab.agents: skills installed from more than one source: ${lib.concatStringsSep ", " duplicateSkills}";
          }
        ];

        # Planning writes each item's spec and tickets to .scratch/<name>/ in the worktree;
        # they are thrown away after the build and must never be committed.
        # ggshield, run by the guard's secret scan, leaves its cache where it found a secret.
        programs.git.ignores = [ ".scratch/" ] ++ lib.optional cfg.guard.enable ".cache_ggshield";

        xdg.configFile."agent-guard/trusted-owners" = lib.mkIf cfg.guard.enable {
          text = lib.concatMapStrings (o: "${o}\n") cfg.guard.trustedOwners;
        };

        home.packages = [
          skillEvals
          cfg.asAgent.package
        ];

        xdg.configFile."as-agent/config.json" = lib.mkIf (asAgentApps != { }) {
          text = builtins.toJSON asAgentApps;
        };
        # A warning, not an assertion: a setup stopped halfway must not block other rebuilds.
        warnings = lib.mapAttrsToList (
          name: role:
          "homelab.agents.asAgent.${name}: ${
            if role.appId == null then "appId" else "keyFile"
          } is not set, so this App is off and agents act as you in its place."
        ) asAgentHalfSet;

        home.file = {
          ".agents/AGENTS.md".source = ./global/AGENTS.md;
          ".agents/lint-rules".source = ./lint-rules;
        }
        // lib.mapAttrs' (n: path: lib.nameValuePair ".agents/skills/${n}" { source = path; }) skills
        // lib.mapAttrs' (
          n: _: lib.nameValuePair ".agents/agents/${n}" { source = ./agents + "/${n}"; }
        ) subagents;
      }

      (lib.mkIf cfg.claude.enable {
        home.file = {
          ".claude/CLAUDE.md".text = ''
            @~/.agents/AGENTS.md
          '';
        }
        // linkEach ".claude/skills" ".agents/skills" (builtins.attrNames skills)
        // linkEach ".claude/agents" ".agents/agents" (builtins.attrNames subagents)
        // lib.optionalAttrs cfg.plugins.own.enable { ".agents/plugins".source = ./plugins; };

        home.activation.homelabAgentsClaudeSettings = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
          settings=${lib.escapeShellArg "${homeDir}/.claude/settings.json"}
          current="$settings"
          [ -f "$settings" ] || current=${pkgs.writeText "empty.json" "{}"}
          tmp="$(mktemp)"
          # The module's own hooks are dropped first, so a disabled option's go and the union
          # below brings back the wanted ones.
          if ${lib.getExe pkgs.jq} -s --argjson owned ${lib.escapeShellArg (builtins.toJSON ownedHookCommands)} '
            def owned: (.command? // null) as $command | $owned | index($command) != null;
            def prune_group:
              if any(.hooks?[]?; owned)
              then .hooks |= map(select(owned | not)) | select(.hooks != [])
              else . end;
            def prune_event:
              if any(.value[]?.hooks?[]?; owned)
              then .value |= map(prune_group) | select(.value != [])
              else . end;
            def prune:
              if any((.hooks // {})[]?[]?.hooks?[]?; owned)
              then .hooks |= with_entries(prune_event) | if .hooks == {} then del(.hooks) else . end
              else . end;
            (.[0] | prune) as $cur | .[1] as $want
            | ($cur * $want)
            | .permissions.deny = ((($cur.permissions.deny // []) + ($want.permissions.deny // [])) | unique)
            | if $want.hooks then
                .hooks = reduce ($want.hooks | keys[]) as $event ($cur.hooks // {};
                  .[$event] = (((.[$event] // []) + $want.hooks[$event]) | unique))
              else . end
          ' "$current" ${settingsFile} > "$tmp"; then
            run mkdir -p "$(dirname "$settings")"
            run install -m 600 "$tmp" "$settings"
          else
            echo "homelab.agents: could not merge into $settings; left it unchanged" >&2
          fi
          rm -f "$tmp"
        '';
      })

      # A copy, not a home.file link: the app edits the prompt in place.
      (lib.mkIf (cfg.claude.enable && cfg.claude.dailyBriefTask.enable) {
        home.activation.homelabAgentsDailyBriefTask = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
          run install -D -T -m 644 ${./scheduled-tasks/daily-pick-up.md} \
            ${lib.escapeShellArg "${homeDir}/.claude/scheduled-tasks/daily-pick-up/SKILL.md"}
        '';
      })

      (lib.mkIf cfg.rtk.enable {
        home.packages = [ cfg.rtk.package ];
        # In auto mode a rewritten command can leave the calls after it without a verdict
        # (anthropics/claude-code#109300). Rewriting file reads has saved no tokens since rtk 1.2.1.
        xdg.configFile."rtk/config.toml".text = ''
          [hooks]
          exclude_commands = ["cat", "head", "tail"]
        '';
      })

      (lib.mkIf cfg.guard.enable { home.packages = [ cfg.guard.package ]; })

      (lib.mkIf (skills ? pick-up) { home.packages = [ cfg.agentLog.package ]; })

      (lib.mkIf
        (lib.any (name: skills ? ${name}) [
          "pr-review"
          "address-pr-review"
          "unblock-pr"
          "feature-development"
          "quick-change"
        ])
        {
          home.packages = [ cfg.prLoop.package ];
        }
      )

      (lib.mkIf cfg.astGrep.enable { home.packages = [ cfg.astGrep.package ]; })

      (lib.mkIf cfg.serena.enable {
        home.packages = [ serena ];
        # Serena writes .serena/ (project.yml, memories) into every project it opens.
        programs.git.ignores = [ ".serena/" ];
      })

      # User-scope MCP servers live in ~/.claude.json, which Claude Code rewrites constantly,
      # so only the `serena` entry is replaced and everything else is kept.
      (lib.mkIf (cfg.serena.enable && cfg.claude.enable) {
        home.activation.homelabAgentsClaudeMcp = lib.hm.dag.entryAfter [ "writeBoundary" ] ''
          state=${lib.escapeShellArg "${homeDir}/.claude.json"}
          current="$state"
          [ -f "$state" ] || current=${pkgs.writeText "empty.json" "{}"}
          tmp="$(mktemp)"
          if ${lib.getExe pkgs.jq} --slurpfile server ${serenaServerFile} \
            '.mcpServers.serena = $server[0]' "$current" > "$tmp"; then
            run install -m 600 "$tmp" "$state"
          else
            echo "homelab.agents: could not register Serena in $state; left it unchanged" >&2
          fi
          rm -f "$tmp"
        '';
      })
    ]
  );
}
