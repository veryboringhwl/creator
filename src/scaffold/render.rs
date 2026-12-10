use std::fs;
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use minijinja::{Environment, context};

use crate::core::util::write_text;
use crate::core::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum ModuleTemplate {
    CustomApp,
    Extension,
    Theme,
}

impl ModuleTemplate {
    pub const ALL: &'static [Self] = &[Self::CustomApp, Self::Extension, Self::Theme];

    pub fn label(self) -> &'static str {
        match self {
            Self::CustomApp => "custom-app    (TSX + React, .tsx)",
            Self::Extension => "extension     (plain TypeScript, .ts)",
            Self::Theme => "theme         (CSS + style-smith, .ts)",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CliNewOpts {
    pub name: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub template: Option<ModuleTemplate>,
    pub dir: Option<PathBuf>,
    pub force: bool,
}

#[derive(Debug, Clone)]
struct ProjectOpts {
    name: String,
    author: String,
    description: String,
    template: ModuleTemplate,
    dir: PathBuf,
    force: bool,
}

pub fn run_new(opts: CliNewOpts) -> Result<()> {
    let cwd = std::env::current_dir().map_err(|e| Error::Scaffold(e.to_string()))?;
    let in_modules_repo = is_modules_repo(&cwd);
    let project = if has_required_cli_args(&opts) {
        build_from_cli(opts)?
    } else {
        run_wizard(&cwd, in_modules_repo)?
    };
    if in_modules_repo {
        scaffold_module(&project)
    } else {
        scaffold_project(&project)
    }
}

fn is_modules_repo(cwd: &Path) -> bool {
    cwd.join("package.json").exists() && cwd.join("modules").is_dir()
        || cwd.join("modules").join("package.json").exists()
}

fn validate_module_name(name: &str) -> Result<()> {
    let valid = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid {
        return Err(Error::Scaffold(format!(
            "module name '{name}' must match ^[a-z0-9][a-z0-9-]*$"
        )));
    }
    Ok(())
}

fn validate_modules_dir(dir: &Path) -> Result<()> {
    use std::path::Component;
    if dir.is_absolute()
        || dir.components().any(|component| {
            matches!(
                component,
                Component::Prefix(_) | Component::RootDir | Component::ParentDir
            )
        })
    {
        return Err(Error::Scaffold(format!(
            "modules directory '{}' must be relative and stay inside the project",
            dir.display()
        )));
    }
    Ok(())
}

fn has_required_cli_args(opts: &CliNewOpts) -> bool {
    opts.name.is_some() && opts.author.is_some() && opts.template.is_some()
}

fn build_from_cli(opts: CliNewOpts) -> Result<ProjectOpts> {
    let name = opts
        .name
        .ok_or_else(|| Error::Scaffold("--name is required in non-interactive mode".into()))?;
    validate_module_name(&name)?;
    let author = opts.author.unwrap_or_else(guess_author);
    let template = opts
        .template
        .ok_or_else(|| Error::Scaffold("--template is required in non-interactive mode".into()))?;
    let dir = opts.dir.unwrap_or_else(|| PathBuf::from("modules"));
    validate_modules_dir(&dir)?;
    let description = opts.description.unwrap_or_default();
    Ok(ProjectOpts {
        name,
        author,
        description,
        template,
        dir,
        force: opts.force,
    })
}

fn run_wizard(cwd: &Path, in_modules_repo: bool) -> Result<ProjectOpts> {
    println!();
    println!("  create-spicetify-module");
    println!();

    let default_name = cwd
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("my-module");

    let name: String = dialoguer::Input::new()
        .with_prompt("Module name")
        .default(default_name.to_string())
        .interact_text()
        .map_err(|e| Error::Scaffold(e.to_string()))?;
    validate_module_name(&name)?;

    let description: String = dialoguer::Input::new()
        .with_prompt("Description")
        .default("A Spicetify v3 module".to_string())
        .allow_empty(true)
        .interact_text()
        .map_err(|e| Error::Scaffold(e.to_string()))?;

    let author: String = dialoguer::Input::new()
        .with_prompt("Author")
        .default(guess_author())
        .interact_text()
        .map_err(|e| Error::Scaffold(e.to_string()))?;

    let template_idx = dialoguer::Select::new()
        .with_prompt("Template")
        .items(ModuleTemplate::ALL.iter().map(|t| t.label()))
        .default(0)
        .interact()
        .map_err(|e| Error::Scaffold(e.to_string()))?;
    let template = ModuleTemplate::ALL[template_idx];

    let dir = if in_modules_repo {
        PathBuf::from("modules")
    } else {
        let input: String = dialoguer::Input::new()
            .with_prompt("Modules directory")
            .default("modules".to_string())
            .interact_text()
            .map_err(|e| Error::Scaffold(e.to_string()))?;
        PathBuf::from(input)
    };
    validate_modules_dir(&dir)?;

    Ok(ProjectOpts {
        name,
        author,
        description,
        template,
        dir,
        force: false,
    })
}

fn guess_author() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "author".to_string())
}

fn scaffold_module(opts: &ProjectOpts) -> Result<()> {
    let module_dir = opts.dir.join(&opts.name);
    if module_dir.exists() && !opts.force {
        return Err(Error::Scaffold(format!(
            "module directory already exists: {} (use --force to overwrite)",
            module_dir.display()
        )));
    }
    fs::create_dir_all(&module_dir).map_err(|source| Error::io(&module_dir, source))?;

    let files = render_module_files(opts);
    for file in &files {
        let dest = module_dir.join(&file.path);
        write_text(&dest, &file.contents)?;
        println!("  + {}", dest.display());
    }
    write_module_assets(&module_dir, opts)?;
    println!();
    println!(
        "Module \"{}\" created ({})",
        opts.name,
        opts.template.label()
    );
    Ok(())
}

fn scaffold_project(opts: &ProjectOpts) -> Result<()> {
    let root = PathBuf::from(&opts.name);
    if root.exists() && !opts.force {
        return Err(Error::Scaffold(format!(
            "project directory already exists: {} (use --force to overwrite)",
            root.display()
        )));
    }
    fs::create_dir_all(&root).map_err(|source| Error::io(&root, source))?;

    let project_files = render_project_files(opts);
    for file in &project_files {
        let dest = root.join(&file.path);
        write_text(&dest, &file.contents)?;
        println!("  + {}", dest.display());
    }
    let module_dir = root.join(&opts.dir).join(&opts.name);
    fs::create_dir_all(&module_dir).map_err(|source| Error::io(&module_dir, source))?;
    let module_files = render_module_files(opts);
    for file in &module_files {
        let dest = module_dir.join(&file.path);
        write_text(&dest, &file.contents)?;
        println!("  + {}", dest.display());
    }
    write_module_assets(&module_dir, opts)?;
    println!();
    println!("Project \"{}\" created!", opts.name);
    println!();
    println!("  cd {}", opts.name);
    println!("  bun run build");
    Ok(())
}

#[derive(Debug)]
struct RenderedFile {
    path: PathBuf,
    contents: String,
}

fn write_module_assets(module_dir: &Path, opts: &ProjectOpts) -> Result<()> {
    let assets = module_dir.join("assets");
    fs::create_dir_all(&assets).map_err(|source| Error::io(&assets, source))?;
    let preview = assets.join("preview.png");
    fs::write(
        &preview,
        include_bytes!("../../templates/assets/preview.png"),
    )
    .map_err(|source| Error::io(&preview, source))?;
    println!("  + {}", preview.display());

    let readme = assets.join("README.md");
    let contents = format!(
        "# {}\n\n{}\n\nCreated by {}.\n",
        opts.name, opts.description, opts.author
    );
    write_text(&readme, &contents)?;
    println!("  + {}", readme.display());
    Ok(())
}

fn render_module_files(opts: &ProjectOpts) -> Vec<RenderedFile> {
    let env = create_env();
    let ctx = context! {
        MODULE_NAME => &opts.name,
        AUTHOR => &opts.author,
        DESCRIPTION => &opts.description,
    };
    module_template_files(opts.template)
        .into_iter()
        .map(|(path, src)| {
            let tmpl = env
                .template_from_str(src)
                .expect("module template compiles");
            let contents = tmpl.render(ctx.clone()).expect("module template renders");
            RenderedFile {
                path: PathBuf::from(path),
                contents,
            }
        })
        .collect()
}

fn render_project_files(opts: &ProjectOpts) -> Vec<RenderedFile> {
    let env = create_env();
    let creator_bin = std::env::current_exe()
        .map(|path| path.to_string_lossy().to_string())
        .unwrap_or_else(|_| "creator".to_string());
    let creator_bin_json = serde_json::to_string(&creator_bin).expect("creator path is valid JSON");
    let creator_bin_json_body = &creator_bin_json[1..creator_bin_json.len() - 1];
    let ctx = context! {
        MODULE_NAME => &opts.name,
        AUTHOR => &opts.author,
        DESCRIPTION => &opts.description,
        CREATOR_VERSION => env!("CARGO_PKG_VERSION"),
        CREATOR_BIN_JSON_BODY => creator_bin_json_body,
    };
    let files: Vec<(&'static str, String)> = project_template_files()
        .into_iter()
        .map(|(path, src)| {
            let tmpl = env
                .template_from_str(src)
                .expect("project template compiles");
            let contents = tmpl.render(ctx.clone()).expect("project template renders");
            (path, contents)
        })
        .collect();
    files
        .into_iter()
        .map(|(path, contents)| RenderedFile {
            path: PathBuf::from(path),
            contents,
        })
        .collect()
}

fn create_env() -> Environment<'static> {
    let mut env = Environment::new();
    env.set_auto_escape_callback(|_name| minijinja::AutoEscape::None);
    env
}

fn module_template_files(template: ModuleTemplate) -> Vec<(&'static str, &'static str)> {
    match template {
        ModuleTemplate::CustomApp => vec![
            ("metadata.json", MODULE_CUSTOM_APP_METADATA),
            ("index.ts", MODULE_CUSTOM_APP_INDEX_TS),
            ("load.ts", MODULE_CUSTOM_APP_LOAD_TS),
            ("patches.ts", MODULE_CUSTOM_APP_PATCHES_TS),
            ("index.css", MODULE_CUSTOM_APP_CSS),
        ],
        ModuleTemplate::Extension => vec![
            ("metadata.json", MODULE_EXTENSION_METADATA),
            ("index.ts", MODULE_EXTENSION_INDEX_TS),
            ("load.ts", MODULE_EXTENSION_LOAD_TS),
            ("patches.ts", MODULE_EXTENSION_PATCHES_TS),
            ("index.css", MODULE_EXTENSION_CSS),
        ],
        ModuleTemplate::Theme => vec![
            ("metadata.json", MODULE_THEME_METADATA),
            ("index.ts", MODULE_THEME_INDEX_TS),
            ("load.ts", MODULE_THEME_LOAD_TS),
            ("index.css", MODULE_THEME_CSS),
        ],
    }
}

fn project_template_files() -> Vec<(&'static str, &'static str)> {
    vec![
        ("package.json", PROJECT_PACKAGE_JSON),
        ("tsconfig.json", PROJECT_TSCONFIG_JSON),
        (".oxfmtrc.json", PROJECT_OXFMTRC_JSON),
        (".oxlintrc.json", PROJECT_OXLINTRC_JSON),
        ("vault.json", PROJECT_VAULT_JSON),
        (".gitignore", PROJECT_GITIGNORE),
        (".editorconfig", PROJECT_EDITORCONFIG),
        ("creator.json", PROJECT_CREATOR_JSON),
        ("scripts/creator.ts", PROJECT_CREATOR_TS),
        ("scripts/modules.ts", PROJECT_MODULES_TS),
        ("scripts/build.ts", PROJECT_BUILD_TS),
        ("scripts/watch.ts", PROJECT_WATCH_TS),
        ("scripts/dev.ts", PROJECT_DEV_TS),
        ("scripts/enable.ts", PROJECT_ENABLE_TS),
        ("scripts/release.ts", PROJECT_RELEASE_TS),
    ]
}

const MODULE_CUSTOM_APP_METADATA: &str = include_str!("../../templates/modules/app/metadata.json");
const MODULE_CUSTOM_APP_INDEX_TS: &str = include_str!("../../templates/modules/app/index.ts");
const MODULE_CUSTOM_APP_LOAD_TS: &str = include_str!("../../templates/modules/app/load.ts");
const MODULE_CUSTOM_APP_PATCHES_TS: &str = include_str!("../../templates/modules/app/patches.ts");
const MODULE_CUSTOM_APP_CSS: &str = include_str!("../../templates/modules/app/index.css");

const MODULE_EXTENSION_METADATA: &str =
    include_str!("../../templates/modules/extension/metadata.json");
const MODULE_EXTENSION_INDEX_TS: &str = include_str!("../../templates/modules/extension/index.ts");
const MODULE_EXTENSION_LOAD_TS: &str = include_str!("../../templates/modules/extension/load.ts");
const MODULE_EXTENSION_PATCHES_TS: &str =
    include_str!("../../templates/modules/extension/patches.ts");
const MODULE_EXTENSION_CSS: &str = include_str!("../../templates/modules/extension/index.css");

const MODULE_THEME_METADATA: &str = include_str!("../../templates/modules/theme/metadata.json");
const MODULE_THEME_INDEX_TS: &str = include_str!("../../templates/modules/theme/index.ts");
const MODULE_THEME_LOAD_TS: &str = include_str!("../../templates/modules/theme/load.ts");
const MODULE_THEME_CSS: &str = include_str!("../../templates/modules/theme/index.css");

const PROJECT_PACKAGE_JSON: &str = include_str!("../../templates/package.json");
const PROJECT_VAULT_JSON: &str = include_str!("../../templates/vault.json");
const PROJECT_GITIGNORE: &str = include_str!("../../templates/gitignore");
const PROJECT_EDITORCONFIG: &str = include_str!("../../templates/.editorconfig");
const PROJECT_TSCONFIG_JSON: &str = include_str!("../../templates/tsconfig.json");
const PROJECT_OXFMTRC_JSON: &str = include_str!("../../templates/.oxfmtrc.json");
const PROJECT_OXLINTRC_JSON: &str = include_str!("../../templates/.oxlintrc.json");
const PROJECT_CREATOR_JSON: &str = include_str!("../../templates/creator.json");
const PROJECT_CREATOR_TS: &str = include_str!("../../templates/scripts/creator.ts");
const PROJECT_MODULES_TS: &str = include_str!("../../templates/scripts/modules.ts");
const PROJECT_BUILD_TS: &str = include_str!("../../templates/scripts/build.ts");

const PROJECT_WATCH_TS: &str = include_str!("../../templates/scripts/watch.ts");
const PROJECT_DEV_TS: &str = include_str!("../../templates/scripts/dev.ts");
const PROJECT_ENABLE_TS: &str = include_str!("../../templates/scripts/enable.ts");
const PROJECT_RELEASE_TS: &str = include_str!("../../templates/scripts/release.ts");
