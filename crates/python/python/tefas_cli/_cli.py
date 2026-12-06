"""Entry point of the `tefas` console script installed by the package."""

import sys


def main() -> None:
    from ._native import run_cli

    try:
        run_cli(["tefas", *sys.argv[1:]])
    except KeyboardInterrupt:
        sys.exit(130)
    except RuntimeError as e:
        print(f"Error: {e}", file=sys.stderr)
        sys.exit(1)


if __name__ == "__main__":
    main()
