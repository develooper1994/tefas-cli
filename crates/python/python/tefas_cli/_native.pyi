"""Type stubs for the compiled ``tefas_cli._native`` extension module (private)."""

class Client:
    """Connected TEFAS client; ``flags`` are ``tefas`` global CLI flags."""

    def __init__(self, flags: list[str] = ...) -> None: ...
    def call(self, name: str, args_json: str = "{}") -> str:
        """Run tool ``name`` with JSON-encoded arguments; returns JSON text."""
        ...

def tool_definitions() -> str:
    """Tool definitions (name, description, JSON schema) as JSON text."""
    ...

def run_cli(argv: list[str]) -> None:
    """Run the ``tefas`` command line; ``argv[0]`` is the program name."""
    ...

def version() -> str:
    """Package version."""
    ...
