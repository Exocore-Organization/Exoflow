//! Only ExoFlow-owned tools have a public Exocore name. Keep plugin and
//! user-registered names intact, even if they end in the same suffix.
macro_rules! names {
    ($($name:literal),+ $(,)?) => {
        pub fn wire_name(name: &str) -> &str {
            match name {
                $($name => concat!($name, "-exocore"),)+
                other => other,
            }
        }
        pub fn local_name(name: &str) -> &str {
            match name {
                $(concat!($name, "-exocore") => $name,)+
                other => other,
            }
        }
    };
}

names!(
    "ask_question",
    "create",
    "read",
    "write",
    "edit",
    "glob",
    "grep",
    "memory",
    "shell",
    "cshell",
    "tree",
    "fetch_site",
    "search",
    "wikipedia",
    "goal_progress",
    "subagents",
);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_and_local_dispatch_round_trip() {
        for tool in crate::tools::builtin_tools() {
            let def = tool.definition();
            let wire = wire_name(&def.name);
            assert_eq!(wire, format!("{}-exocore", def.name));
            assert_eq!(wire_name(wire), wire);
            assert_eq!(def.to_api_format()["function"]["name"], wire);
            assert_eq!(local_name(wire), def.name);
            assert!(crate::tools::get_tool(wire).is_some());
        }
        for id in [
            "mcp_studio_tree",
            "mcp_studio_read-exocore",
            "third-party-exocore",
        ] {
            assert_eq!(wire_name(id), id);
            assert_eq!(local_name(id), id);
        }
        assert_eq!(
            crate::tools::normalize_tool_call(
                "shell-exocore",
                serde_json::json!({"commandLine":"pwd"})
            )
            .0,
            "shell"
        );
    }
}
