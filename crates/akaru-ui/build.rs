use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

struct Mount {
    file: &'static str,
    component: &'static str,
    name: &'static str,
    interface: &'static str,
    wiring: &'static str,
}

const MOUNTS: [Mount; 4] = [
    Mount {
        file: "home.slint",
        component: "StyleHome",
        name: "StyleHomes",
        interface: "    in-out property <length> scroll;\n",
        wiring: "        scroll <=> root.scroll;\n",
    },
    Mount {
        file: "navigation.slint",
        component: "StyleNavigation",
        name: "StyleNavigations",
        interface: "    in property <float> menu-presence;
    callback open(int);
    callback drag();
    callback toggle-maximize();
",
        wiring: "        menu-presence: root.menu-presence;
        open(key) => { root.open(key); }
        drag => { root.drag(); }
        toggle-maximize => { root.toggle-maximize(); }
",
    },
    Mount {
        file: "phone/home.slint",
        component: "StyleHome",
        name: "PhoneHomes",
        interface: "    in-out property <length> scroll;\n",
        wiring: "        scroll <=> root.scroll;\n",
    },
    Mount {
        file: "phone/navigation.slint",
        component: "StyleNavigation",
        name: "PhoneNavigations",
        interface: "    in property <float> menu-presence;
    callback open(int);
    callback drag();
    callback toggle-maximize();
",
        wiring: "        menu-presence: root.menu-presence;
        open(key) => { root.open(key); }
        drag => { root.drag(); }
        toggle-maximize => { root.toggle-maximize(); }
",
    },
];

fn main() {
    let interface = folder("CARGO_MANIFEST_DIR").join("ui");
    let generated = folder("OUT_DIR");

    mount_styles(&interface.join("styles"), &generated).expect("the styles are mounted");

    let config = slint_build::CompilerConfiguration::new()
        .with_style("fluent-dark".into())
        .with_include_paths(vec![generated]);

    println!("cargo:rerun-if-changed=ui/styles");
    slint_build::compile_with_config(interface.join("app.slint"), config)
        .expect("the Slint interface compiles");
}

fn folder(variable: &str) -> PathBuf {
    env::var_os(variable)
        .map(PathBuf::from)
        .expect("cargo names its folders")
}

fn mount_styles(styles: &Path, generated: &Path) -> io::Result<()> {
    let mut folders = fs::read_dir(styles)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<_>>>()?;

    folders.retain(|folder| folder.is_dir());
    folders.sort();

    let keys = listed(folders.iter());
    let navigations = listed(
        folders
            .iter()
            .filter(|folder| folder.join("navigation.slint").is_file()),
    );
    let phones = listed(
        folders
            .iter()
            .filter(|folder| folder.join("phone/home.slint").is_file()),
    );
    let mut source = format!(
        "export global MountedStyles {{\n    out property <[string]> keys: [{keys}];\n    out property <[string]> navigations: [{navigations}];\n    out property <[string]> phones: [{phones}];\n}}\n"
    );

    for mount in &MOUNTS {
        source.push_str(&mounted(&folders, mount));
    }

    store(&generated.join("mounted-styles.slint"), &source)?;
    store(&generated.join("style-data.slint"), &offered(&folders)?)
}

fn store(target: &Path, source: &str) -> io::Result<()> {
    if fs::read_to_string(target).is_ok_and(|previous| previous == source) {
        return Ok(());
    }
    fs::write(target, source)
}

fn offered(folders: &[PathBuf]) -> io::Result<String> {
    let mut source = String::new();

    for folder in folders {
        let path = folder.join("data.slint");

        if !path.is_file() {
            continue;
        }

        let names = fs::read_to_string(&path)?
            .lines()
            .filter_map(|line| line.strip_prefix("export "))
            .filter_map(|line| line.split_whitespace().nth(1))
            .collect::<Vec<_>>()
            .join(", ");
        let path = path.to_string_lossy().replace('\\', "/");

        source.push_str(&format!("export {{ {names} }} from \"{path}\";\n"));
    }

    Ok(source)
}

fn listed<'a>(folders: impl Iterator<Item = &'a PathBuf>) -> String {
    folders
        .map(|folder| format!("{:?}", key(folder)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn key(folder: &Path) -> String {
    folder
        .file_name()
        .expect("a style folder has a name")
        .to_string_lossy()
        .into_owned()
}

fn mounted(folders: &[PathBuf], mount: &Mount) -> String {
    let Mount {
        file,
        component,
        name,
        interface,
        wiring,
    } = mount;
    let mut imports = String::new();
    let mut branches = String::new();

    for (index, folder) in folders.iter().enumerate() {
        let mut path = folder.join(file);

        if !path.is_file() {
            if *file != "home.slint" {
                continue;
            }
            path = folder.join("../../home/carousel-page.slint");
        }

        let path = path.to_string_lossy().replace('\\', "/");
        let key = key(folder);

        imports.push_str(&format!(
            "import {{ {component} as {name}{index} }} from \"{path}\";\n"
        ));
        branches.push_str(&format!(
            "    if root.key == \"{key}\": {name}{index} {{\n        width: root.width;\n        height: root.height;\n{wiring}    }}\n"
        ));
    }

    format!(
        "\n{imports}\nexport component {name} inherits Rectangle {{\n    in property <string> key;\n{interface}\n{branches}}}\n"
    )
}
