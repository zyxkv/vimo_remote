import contextlib
import importlib.machinery
import importlib.util
import io
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock
import wave


SCRIPT = Path(__file__).parents[1] / "scripts" / "xiaomi-vibe-asr"
LOADER = importlib.machinery.SourceFileLoader("xiaomi_vibe_asr_adapter", str(SCRIPT))
SPEC = importlib.util.spec_from_loader(LOADER.name, LOADER)
assert SPEC is not None
ASR = importlib.util.module_from_spec(SPEC)
LOADER.exec_module(ASR)


class AdapterFixture:
    def __init__(self, directory: Path) -> None:
        self.directory = directory
        self.root = directory / "sherpa-onnx"
        self.cli = self.root / "current" / "bin" / "sherpa-onnx-offline"
        self.cli.parent.mkdir(parents=True)
        (self.root / "current" / "lib").mkdir()
        self.cli.write_text("fixture", encoding="utf-8")
        self.cli.chmod(0o755)

        self.sense_directory = self.root / ASR.SENSEVOICE_DIRECTORY
        self.paraformer_directory = self.root / ASR.PARAFORMER_DIRECTORY
        for model_directory in (self.sense_directory, self.paraformer_directory):
            model_directory.mkdir()
            (model_directory / "model.int8.onnx").write_bytes(b"model")
            (model_directory / "tokens.txt").write_text("token", encoding="utf-8")

        self.wav = directory / "recording.wav"
        with wave.open(str(self.wav), "wb") as output:
            output.setnchannels(1)
            output.setsampwidth(2)
            output.setframerate(16_000)
            output.writeframes(b"\x00\x01" * 1_600)

    def environment(self, backend: str = "sensevoice") -> dict[str, str]:
        return {
            "XIAOMI_VIBE_ASR_BACKEND": backend,
            "XIAOMI_VIBE_SHERPA_ROOT": str(self.root),
        }


class AsrAdapterTests(unittest.TestCase):
    def run_main(
        self,
        fixture: AdapterFixture,
        completed: subprocess.CompletedProcess[str],
        backend: str = "sensevoice",
    ):
        stdout = io.StringIO()
        stderr = io.StringIO()
        with (
            mock.patch.dict(os.environ, fixture.environment(backend), clear=True),
            mock.patch.object(ASR.subprocess, "run", return_value=completed) as run,
            contextlib.redirect_stdout(stdout),
            contextlib.redirect_stderr(stderr),
        ):
            status = ASR.main([str(fixture.wav)])
        return status, stdout.getvalue(), stderr.getvalue(), run

    def test_sensevoice_emits_only_the_json_transcript(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            fixture = AdapterFixture(Path(temporary))
            completed = subprocess.CompletedProcess(
                [],
                0,
                'loading model\n'
                '{"lang":"zh","text":" 开放时间早上9点至下午5点。 "}\n',
                "runtime note\n",
            )
            status, stdout, stderr, run = self.run_main(fixture, completed)

        self.assertEqual(status, 0)
        self.assertEqual(stdout, "开放时间早上9点至下午5点。\n")
        self.assertIn("[sensevoice] loading model", stderr)
        self.assertIn("[sensevoice] runtime note", stderr)
        command = run.call_args.args[0]
        self.assertIn("--sense-voice-language=zh", command)
        self.assertIn("--sense-voice-use-itn=1", command)
        self.assertIn("--num-threads=4", command)
        self.assertIn("--provider=cpu", command)
        self.assertEqual(command[-1], str(fixture.wav))
        runtime_environment = run.call_args.kwargs["env"]
        self.assertTrue(
            runtime_environment["LD_LIBRARY_PATH"].startswith(
                str(fixture.root / "current" / "lib")
            )
        )

    def test_paraformer_uses_its_int8_model(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            fixture = AdapterFixture(Path(temporary))
            completed = subprocess.CompletedProcess([], 0, '{"text":"中文测试"}\n', "")
            status, stdout, stderr, run = self.run_main(
                fixture, completed, backend="paraformer"
            )

        self.assertEqual((status, stdout, stderr), (0, "中文测试\n", ""))
        command = run.call_args.args[0]
        self.assertIn(
            f"--paraformer={fixture.paraformer_directory / 'model.int8.onnx'}",
            command,
        )
        self.assertIn("--model-type=paraformer", command)

    def test_rejects_multiple_transcripts_for_one_wav(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            fixture = AdapterFixture(Path(temporary))
            completed = subprocess.CompletedProcess(
                [], 0, '{"text":"第一段"}\n{"text":"第二段"}\n', ""
            )
            status, stdout, stderr, _ = self.run_main(fixture, completed)

        self.assertEqual(status, ASR.EXIT_RUNTIME)
        self.assertEqual(stdout, "")
        self.assertIn("2 transcripts for one WAV", stderr)

    def test_non_json_sherpa_output_is_never_used_as_transcript(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            fixture = AdapterFixture(Path(temporary))
            completed = subprocess.CompletedProcess([], 0, "plain diagnostic\n", "")
            status, stdout, stderr, _ = self.run_main(fixture, completed)

        self.assertEqual(status, ASR.EXIT_NO_TEXT)
        self.assertEqual(stdout, "")
        self.assertIn("plain diagnostic", stderr)
        self.assertIn("returned no text", stderr)

    def test_whisper_backend_remains_available(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            fixture = AdapterFixture(Path(temporary))
            whisper_cli = fixture.directory / "whisper-cli"
            whisper_model = fixture.directory / "ggml-small.bin"
            whisper_cli.write_text("fixture", encoding="utf-8")
            whisper_cli.chmod(0o755)
            whisper_model.write_bytes(b"model")
            environment = fixture.environment("whisper")
            environment.update(
                {
                    "HOME": str(fixture.directory),
                    "XIAOMI_VIBE_WHISPER_CLI": str(whisper_cli),
                    "XIAOMI_VIBE_WHISPER_MODEL": str(whisper_model),
                }
            )
            completed = subprocess.CompletedProcess([], 0, "  旧方案\n仍可用  \n", "")
            stdout = io.StringIO()
            stderr = io.StringIO()
            with (
                mock.patch.dict(os.environ, environment, clear=True),
                mock.patch.object(ASR.subprocess, "run", return_value=completed) as run,
                contextlib.redirect_stdout(stdout),
                contextlib.redirect_stderr(stderr),
            ):
                status = ASR.main([str(fixture.wav)])

        self.assertEqual(status, 0)
        self.assertEqual(stdout.getvalue(), "旧方案 仍可用\n")
        self.assertEqual(stderr.getvalue(), "")
        self.assertIn("--no-prints", run.call_args.args[0])

    def test_rejects_wav_with_wrong_format_before_starting_recognizer(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            fixture = AdapterFixture(Path(temporary))
            with wave.open(str(fixture.wav), "wb") as output:
                output.setnchannels(2)
                output.setsampwidth(2)
                output.setframerate(44_100)
                output.writeframes(b"\x00\x00" * 2)
            with mock.patch.dict(os.environ, fixture.environment(), clear=True):
                with self.assertRaises(ASR.AsrError) as caught:
                    ASR._validate_wav(fixture.wav)

        self.assertEqual(caught.exception.exit_code, ASR.EXIT_USAGE)
        self.assertIn("16 kHz mono 16-bit PCM", str(caught.exception))


if __name__ == "__main__":
    unittest.main()
