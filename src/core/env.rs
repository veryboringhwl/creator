#[derive(Debug, Clone, Copy)]
pub struct BuildEnvironment {
    pub dev: bool,
    pub source_map: bool,
    pub react_compiler: bool,
}

impl BuildEnvironment {
    pub fn current(dev: bool, source_map: bool, react_compiler: bool) -> Self {
        Self {
            dev,
            source_map,
            react_compiler,
        }
    }
}
