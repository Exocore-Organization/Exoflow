# Plugins, MCP and skills

Use `/plugins` for installed services, the local marketplace, MCP servers and skills. Left and Right switch tabs. Up and Down select an item. Type or paste to filter by name or description across tabs. Backspace edits the search and Ctrl+U clears it. Home, End and Page Up or Page Down move through longer lists.

Press Enter on an installed item to see actions and Esc to return. Tab toggles an installed service or skill. Re-enabling a service with startup checks requires approval. The pane shows the latest health result, transport, startup policy and source for the selected server. No service starts when browsing the catalog.

- `/plugins search <text>` opens filtered installed items.
- `/plugins market <text>` filters marketplace entries. Enter opens a review for installation or replacement. Review the source, use Page Up and Page Down for longer details and select Confirm to save. Esc or Ctrl+C cancels.
- `/plugins mcp` lists servers. Use `/plugins mcp add` for setup or `/plugins mcp remove <name>` to review removal. The `delete` and `rm` subcommands also work. Built-in ExoMotion can be disabled.
- `/plugins skills` and `/skills` open the skills tab. Select the install action to fill the command line, then add a local Markdown path or HTTPS URL. Only managed project copies can be removed.

The marketplace reads an operator-managed JSON array at `plugins/catalog.json` under the application data directory. Each object has four strings named `name`, `version`, `description` and `url`. Names are unique and the URL must use HTTPS or loopback HTTP without credentials, query or fragment. Version and description are publisher claims. Verify the source before confirming installation or replacement. Reopen the browser after changing the catalog to reload the listings. An empty catalog has no third-party listings. The format draws on [marketplace metadata](https://code.claude.com/docs/en/plugin-marketplaces).

Use the MCP tab to configure a server. For Streamable HTTP provide a JSON object with a `url`. For stdio supply a local `command` with optional `args` array and `env` map. Keep secrets out of the command and arguments. A local executable runs with your account's OS permissions. Only configure trusted programs. The app restricts inherited environment variables. The protocol follows [MCP transports](https://modelcontextprotocol.io/specification/2025-06-18/basic/transports) and the [initialization lifecycle](https://modelcontextprotocol.io/specification/2025-06-18/basic/lifecycle). The HTTP implementation negotiates 2025-06-18 or 2025-03-26, supports JSON and SSE responses to client POSTs, pagination and session IDs. OAuth, unsolicited server requests and stream resumption are unimplemented.

Start typing `@name` as a separate word to search the enabled local inventory. The list shows a short description and whether the match is a plugin, a skill or both. Select with Up and Down, press Enter or Tab to complete, or Esc to close. Add your instruction and press Enter to submit. [Composer preview](mentions.png)

Mention `@name` as a separate word to request a server or the matching Markdown skill for the turn. In Ask and Workspace, mentioning `@exomotion` connects directly to the local editor. Other MCP connections and individual tool calls still ask for approval. With `/access full`, an explicit mention like `@exomotion` authorizes the enabled server and its tools for that turn. Plan and Read only block remote tools. ExoFlow accepts single Markdown files via `/skills install <source>` and asks before overwriting or deleting. Skills supply untrusted reference text. Only install reviewed content. Full [Agent Skills](https://agentskills.io/specification) directory packages are outside this importer.

## Connection checks

Use `/plugins startup NAME required` or `/plugins startup NAME optional` to review and enable connection checks on launch. A local stdio check starts the configured program. Use only trusted local executables. Set the policy to `off` to stop checking automatically. Up to eight servers initialize concurrently, with required checks first. You can edit the composer during checks. Required checks hold submission until they finish or time out. Optional failures leave the conversation available.

Use `/plugins health` for the latest results, `/plugins retry NAME` for a new handshake, and `/plugins tools NAME` for cached tool names. A check runs up to two four-second discovery attempts with a short backoff. The check closes its connection. Mentioning a server opens a fresh session under the current access policy. ExoFlow never retries an editing operation automatically.

## ExoMotion

ExoFlow probes the optional local editor at `http://127.0.0.1:20343/mcp`. The probe checks the reported service identity and a minimum set of actual tool names. Absence is nonfatal. Disable the built-in entry on the MCP tab. With the editor running, type `@exomotion` followed by the task. This mention authorizes discovery only for the exact name and loopback URL above. A different address or a local command named exomotion follows the normal MCP connection policy. ExoFlow ranks the discovered tools and bounds their schema size. Ask and Workspace still prompt for each tool call. Preview PNGs go to private artifacts. Text-only providers receive metadata and an artifact path.

With the local editor running, use `cargo test -p exoflow local_editor_discovers_without_prompt -- --ignored` to verify HTTP discovery in Ask and Workspace. The test denies the proposed project query before it reaches the editor.

The SDK integration test below requires a trusted binary supporting `mcp-stdio`. It runs against its own disposable library. It creates a project, updates a layer, adds an effect, sets the playhead, verifies changed pixels, tests an invalid layer ID, restarts the server and reads back project state.

```sh
EXOFLOW_TEST_EDITOR=/absolute/path/to/exomotion cargo test --workspace --test exomotion -- --ignored --nocapture
```

The local ExoMotion 1.1.0 test returned 89 tools and 3,286 changed pixels in a 480 × 270 effect comparison. The preview below came from the SDK test. This verifies the editor's stdio interface independently of model availability.

![Rendered ExoMotion preview of the rotated green test layer](exomotion-preview.png)
