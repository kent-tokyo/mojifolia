#!/usr/bin/env python3
"""Unpack a bundle as an app would, start the server from its manifest and read
a stored PDF and an image: bundle.py file.mcpb"""
import json, os, pathlib, shutil, subprocess, sys, tempfile, zipfile

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent.parent
sys.path.insert(0, str(HERE.parent.parent / "tests"))
from sample_pdf import pdf


def main():
    with tempfile.TemporaryDirectory() as tmp:
        unpacked, documents = pathlib.Path(tmp, "bundle"), pathlib.Path(tmp, "documents")
        with zipfile.ZipFile(sys.argv[1]) as z:
            z.extractall(unpacked)
            for info in z.infolist():
                if os.name == "posix" and info.external_attr >> 16:
                    (unpacked / info.filename).chmod(info.external_attr >> 16 & 0o777)
        (documents / "書類").mkdir(parents=True)
        (documents / "書類/安全.pdf").write_bytes(pdf())
        shutil.copy(ROOT / "tests/fixtures/tables/plain-ja.png", documents)

        config = json.loads((unpacked / "manifest.json").read_text(encoding="utf-8"))["server"]["mcp_config"]
        command = [a.replace("${__dirname}", str(unpacked)).replace("${user_config.folder}", str(documents))
                   for a in [config["command"], *config["args"]]]
        server = subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8")

        def send(message):
            server.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
            server.stdin.flush()

        def request(method, params):
            send({"id": 1, "method": method, "params": params})
            return json.loads(server.stdout.readline())["result"]

        def call(tool, **arguments):
            result = request("tools/call", {"name": tool, "arguments": arguments})
            text = result["content"][0]["text"]
            assert not result.get("isError"), text
            return json.loads(text)

        try:
            request("initialize", {"protocolVersion": "2025-11-25", "capabilities": {},
                                   "clientInfo": {"name": "test", "version": "1"}})
            send({"method": "notifications/initialized"})
            assert call("list_files")["files"] == ["plain-ja.png"]
            files = call("list_files", folder="書類")["files"]
            assert files == ["書類/安全.pdf"], files
            assert call("read_sds", path=files[0])["cas_numbers"][0]["number"] == "64-17-5"
            page = call("read_document", path="plain-ja.png", language="ja", orient=True)["pages"][0]
            assert page["source"] == "ocr" and len(page["text"]) > 20, page
        finally:
            server.stdin.close()
            server.wait(10)
    print("ok")


if __name__ == "__main__":
    main()
