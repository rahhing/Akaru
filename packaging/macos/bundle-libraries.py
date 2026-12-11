import shutil
import subprocess
import sys
from pathlib import Path


def tool(*command):
    return subprocess.check_output(command, text=True)


def dependencies(binary):
    install_name = tool("otool", "-D", binary).splitlines()[1:]
    for line in tool("otool", "-L", binary).splitlines()[1:]:
        if " (compatibility version" in line:
            dependency = line.strip().split(" (compatibility version", 1)[0]
            if dependency not in install_name:
                yield dependency


def runpaths(binary):
    command = None
    for line in tool("otool", "-l", binary).splitlines():
        words = line.strip().split(maxsplit=1)
        if words and words[0] == "cmd":
            command = words[1]
        elif command == "LC_RPATH" and words and words[0] == "path":
            yield words[1].rsplit(" (offset ", 1)[0]


def expand(path, original, executable):
    if path.startswith("@loader_path/"):
        return original.parent / path.removeprefix("@loader_path/")
    if path.startswith("@executable_path/"):
        return executable.parent / path.removeprefix("@executable_path/")
    return Path(path)


def resolve(path, original, executable, search):
    if path.startswith("@rpath/"):
        relative = path.removeprefix("@rpath/")
        candidates = [
            expand(prefix, owner, executable) / relative
            for owner in (original, executable)
            for prefix in runpaths(owner)
        ]
        candidates.extend([original.parent / relative, search / relative])
    else:
        candidates = [expand(path, original, executable)]
    return next(candidate.resolve(strict=True) for candidate in candidates if candidate.is_file())


def bundle(executable, frameworks, search):
    pending = [(executable, executable)]
    copied = {}
    while pending:
        source, destination = pending.pop()
        for name in dependencies(source):
            if name.startswith(("/usr/lib/", "/System/Library/")):
                continue
            try:
                dependency = resolve(name, source, executable, search)
            except StopIteration:
                raise RuntimeError(f"Could not resolve {name} referenced by {source.name}") from None
            if dependency == source.resolve():
                continue
            leaf = dependency.name
            target = frameworks / leaf
            if leaf not in copied:
                shutil.copyfile(dependency, target)
                target.chmod(0o755)
                tool("install_name_tool", "-id", f"@rpath/{leaf}", target)
                copied[leaf] = dependency
                pending.append((dependency, target))
            if copied[leaf] != dependency:
                raise RuntimeError(f"Two dylibs have the filename {leaf}")
            relative = "../Frameworks/" if destination == executable else ""
            tool("install_name_tool", "-change", name, f"@loader_path/{relative}{leaf}", destination)


bundle(*(Path(argument).resolve() for argument in sys.argv[1:]))
