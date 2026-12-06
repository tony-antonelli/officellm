import json
import os
import sys
import warnings

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
warnings.filterwarnings("ignore")
os.environ.setdefault("HF_HUB_DISABLE_SYMLINKS_WARNING", "1")

REPO = "hexgrad/Kokoro-82M"
SR = 24000

def main():
    with open(sys.argv[1], encoding="utf-8") as f:
        jobs = json.load(f)
    import numpy as np
    import soundfile as sf
    from kokoro import KModel, KPipeline

    model = KModel(repo_id=REPO).eval()
    pipes = {}

    def pipe(voice):
        code = voice[:1] if voice[:1] in ("a", "b") else "a"
        if code not in pipes:
            pipes[code] = KPipeline(lang_code=code, repo_id=REPO, model=model)
        return pipes[code]

    for j in jobs:
        voice = j.get("voice") or "af_heart"
        err = None
        try:
            parts = []
            for r in pipe(voice)(j["text"], voice=voice, speed=float(j.get("speed") or 1)):
                if r.audio is not None:

                    parts.append(np.asarray(r.audio.tolist(), dtype=np.float32))
            if not parts:
                raise RuntimeError("Kokoro không ra âm thanh")
            sf.write(j["out"], np.concatenate(parts), SR)
        except Exception as e:
            err = f"{type(e).__name__}: {e}"
        print(json.dumps({"out": j["out"], "ok": err is None, "error": err}, ensure_ascii=False), flush=True)

if __name__ == "__main__":
    main()
