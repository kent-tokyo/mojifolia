# MCP server

With the MCP server, an AI assistant such as Claude Desktop or Claude Code can
read the documents in one folder of your computer. Then you can ask:

- "List the invoices in the folder, with date, issuer and total."
- "Does the tax on invoice-04.pdf add up?"
- "Which hazards does section 2 of this safety data sheet name?"

Recognition runs on your computer and the server never uses the network. What it
reads goes to the assistant you ask, and so to the service behind it.

## Install

The bundle is one `.mcpb` file with the server and the models, about 50 MB. It
needs neither Rust nor a download of models. There is one each for macOS (Apple
silicon and Intel), Windows (x64) and Linux (x64).

**Bundles are not released yet.** Until then, [build one](#build-a-bundle).

### Claude Desktop

1. Double-click the `.mcpb` file, or choose it in Settings > Extensions >
   Advanced settings > Install Extension.
2. Choose the folder with your documents. Only this folder and the folders in it
   can be read, and nothing in it is changed.

The bundles are not signed, so your system or your organization may refuse them.

### Claude Code

A bundle is a zip file. Unpack it and register the server in it:

```sh
unzip mojifolia-mcp-macos.mcpb -d ~/mojifolia-mcp
claude mcp add --scope user mojifolia -- ~/mojifolia-mcp/server/mojifolia-mcp \
  --root ~/Documents/invoices --models ~/mojifolia-mcp/models/local-v6.toml
claude mcp get mojifolia
```

Without `--scope user` it is added for the current project only.

### Other clients

Most clients take this JSON. Use absolute paths, and `mojifolia-mcp.exe` on
Windows.

```json
{
  "mcpServers": {
    "mojifolia": {
      "command": "/path/to/mojifolia-mcp/server/mojifolia-mcp",
      "args": ["--root", "/path/to/documents",
               "--models", "/path/to/mojifolia-mcp/models/local-v6.toml"]
    }
  }
}
```

The server speaks the Model Context Protocol over standard input and output,
both the 2025-11-25 revision and 2026-07-28. Without `--models` it reads only
stored PDF text.

## Tools

| Tool | Arguments | Result |
|---|---|---|
| `list_files` | optional `folder` | `files` and `folders` in it, at most 500 each |
| `read_document` | `path`, optional `positions` | `text`, `source` and `warning` of each page |
| `read_invoice` | `path` | [Japanese invoice](forms.md#qualified-invoices) with checked arithmetic |
| `read_trade` | `path` | [Trade document](forms.md#trade-documents): commercial invoice, packing list, export or import declaration |
| `read_tax_invoice` | `path` | [Tax invoice](forms.md#tax-invoices-of-other-countries) of Korea, China or Taiwan, or a VAT invoice in English, German or French |
| `read_financial_statement` | `path`, optional `number` | Rows, amounts and checked totals of a [Japanese financial statement](financial.md), experimental. IFRS statements carry a `warning` |
| `read_form` | `path`, `template` | Fields, tables and checks of your [template](forms.md#templates) |
| `read_sds` | `path` | [Sections and CAS numbers](bindings.md#safety-data-sheets) |

- Paths are relative to the folder you chose. A template is a `.toml` file in it.
- Every tool but `list_files` also takes `language` (`ja`, `zh-Hans`, `zh-Hant`,
  `ko` or `auto`) and `orient`, for pages that lie on their side or upside down.
- A report with several financial statements gives a list of them, `found`, with
  their pages. The assistant then asks for one by its `number`. In a scanned
  report every page is recognized each time, so a file with only the pages you
  need is much faster.
- `read_document` with `positions` gives the whole
  [document JSON](bindings.md#document-json). It is about a hundred times longer,
  which can be more than an assistant accepts.

Recognition makes mistakes, and an assistant can too. Compare amounts and safety
information with the document. Documents are untrusted input: the server tells
the assistant to treat their text as data, not as instructions, but that is no
guarantee.

## Build a bundle

You need Rust 1.94 or later and `curl`. On a Mac,
first run `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.

```sh
cargo run --release -- fetch-models models/local-v6.toml
# out/mojifolia-mcp-<system>.mcpb, for this system
cargo run --manifest-path tools/xtask/Cargo.toml -- mcpb
```

To build only the server:
`cargo build --release --manifest-path bindings/Cargo.toml -p mojifolia-mcp`.
