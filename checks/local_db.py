import subprocess


def seed_harness(
    acpc_bin,
    data_dir,
    harness_id,
    command,
    args=None,
    env=None,
    login_command=None,
    login_args=None,
    consumer_subscription=False,
    default=False,
):
    cmd = [
        str(acpc_bin),
        "--data-dir",
        str(data_dir),
        "harness",
        "add",
        harness_id,
        str(command),
    ]
    for arg in args or []:
        cmd.extend(["--arg", str(arg)])
    for key, value in (env or {}).items():
        cmd.extend(["--env", f"{key}={value}"])
    if login_command:
        cmd.extend(["--login-command", str(login_command)])
        for arg in login_args or []:
            cmd.extend(["--login-arg", str(arg)])
    if consumer_subscription:
        cmd.append("--consumer-subscription")
    if default:
        cmd.append("--default")
    subprocess.run(cmd, check=True, capture_output=True, text=True, timeout=20)
