"""Offline GitHub responses used by the release governance tests."""


def github_responses(config: dict) -> dict[str, object]:
    repository = config["policy"]["repository"]
    ruleset = {
        "id": 7,
        "name": config["policy"]["branch_ruleset_name"],
        "target": "branch",
        "enforcement": "active",
    }
    details = {
        "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"]}},
        "bypass_actors": [
            {
                "actor_id": None,
                "actor_type": "OrganizationAdmin",
                "bypass_mode": "always",
            },
            {"actor_id": 1921261, "actor_type": "User", "bypass_mode": "always"},
        ],
        "rules": [
            {"type": name}
            for name in (
                "creation",
                "deletion",
                "non_fast_forward",
                "required_linear_history",
                "required_signatures",
                "update",
            )
        ]
        + [
            {
                "type": "pull_request",
                "parameters": {
                    "required_approving_review_count": 1,
                    "require_code_owner_review": True,
                    "dismiss_stale_reviews_on_push": True,
                    "require_last_push_approval": True,
                },
            },
            {
                "type": "code_scanning",
                "parameters": {
                    "code_scanning_tools": [
                        {
                            "tool": "CodeQL",
                            "security_alerts_threshold": "all",
                            "alerts_threshold": "all",
                        }
                    ]
                },
            },
        ],
    }
    responses = {
        f"repos/{repository}": {
            "default_branch": "main",
            "security_and_analysis": {
                "secret_scanning": {"status": "disabled"},
                "secret_scanning_push_protection": {"status": "disabled"},
            },
        },
        f"repos/{repository}/rulesets": [ruleset],
        f"repos/{repository}/rulesets/7": details,
        f"repos/{repository}/actions/permissions/workflow": {
            "default_workflow_permissions": "read",
            "can_approve_pull_request_reviews": False,
        },
        f"repos/{repository}/code-scanning/default-setup": {
            "state": "configured",
            "query_suite": "default",
            "schedule": "weekly",
            "languages": ["actions", "python", "rust"],
        },
        f"repos/{repository}/actions/permissions": {
            "enabled": True,
            "allowed_actions": "all",
            "sha_pinning_required": False,
        },
        f"repos/{repository}/actions/runners": {"total_count": 0, "runners": []},
        "orgs/valkyoth/actions/runner-groups?visible_to_repository=cloud-sdk&per_page=100": {"total_count": 0, "runner_groups": []},
    }
    return responses
