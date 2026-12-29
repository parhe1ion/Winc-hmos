"""OH-11 在 MateBook Pro 2in1 模拟器上复测调试包，窗口和标签顺序见 runtime.md。"""

import argparse
import json
import math
from pathlib import Path
import re
import subprocess
import tempfile
import time


def samples():
    root = Path(tempfile.mkdtemp(prefix="winc-soak-"))
    (root / "5-data.json").write_text('{"id":42,"name":"鸿蒙","data":[true,false,3]}', encoding="utf-8")
    with (root / "large-100m.txt").open("wb") as text:
        for row in range(1, 819201):
            line = f"{row:06} Winc large-file row AABBCCDD ".ljust(127, ".")
            text.write((line + "\n").encode("ascii"))
    print(root)


def frame_times(log, start, end):
    frames = []
    for line in log.splitlines():
        stamp = re.match(r"^(\d+\.\d+) ", line)
        if not stamp or not start <= float(stamp[1]) <= end:
            continue
        if "失败" in line or "超时" in line:
            raise RuntimeError(line)
        match = re.search(r"CPUI 已提交 2090 × 1324，缩放 1\.90，耗时 (\d+) us", line)
        if match:
            frames.append(int(match[1]))
    if not frames:
        raise RuntimeError("未收到本轮绘制记录，请检查调试包、显示密度和窗口大小")
    return frames


def run(device, seconds):
    def shell(command):
        return subprocess.check_output(
            ["hdc", "-t", device, "shell", command], text=True, timeout=25
        ).strip()

    pid = shell("pidof dev.winc.cpui")
    if not pid.isdecimal():
        raise RuntimeError("请先在模拟器打开 Winc 调试包")

    def check_window():
        path = f"/data/local/tmp/winc-soak-{pid}.json"
        layout = shell(f"uitest dumpLayout -p {path} >/dev/null && cat {path} && rm -f {path}")
        active = [
            item["attributes"] for item in json.loads(layout)["children"]
            if item["attributes"].get("focused") == "true"
        ]
        if (len(active) != 1 or active[0].get("bundleName") != "dev.winc.cpui"
                or active[0].get("bounds") != "[515,281][2605,1675]"
                or shell("pidof dev.winc.cpui") != pid):
            raise RuntimeError("前台窗口、尺寸或进程已改变，停止测试")

    def log():
        return shell(f"hilog -x -P {pid} -T WincCPUI -v epoch | tail -400")

    check_window()
    frame_times(log(), 0, math.inf)
    started = time.monotonic()
    frames = []
    rounds = restores = 0
    while time.monotonic() - started < seconds:
        check_window()
        if time.monotonic() - started >= 115 + restores * 120:
            shell("uitest uiInput click 2460 315 >/dev/null; sleep 0.7; "
                  "aa start -a EntryAbility -b dev.winc.cpui; sleep 0.85")
            check_window()
            restores += 1
        step = 45 if rounds % 10 < 6 else -45
        wheel = f" -s {step} -i 220" * 16
        marks = shell(f"date +%s%3N; uinput -M -m 1470 830{wheel} >/dev/null; "
                      "sleep 0.22; date +%s%3N")
        start, end = (int(t) / 1000 for t in marks.split())
        if end - start < 2.5:
            raise RuntimeError("滚轮事件没有按预期发送")
        check_window()
        shell("uinput -M -m 1332 399 -c 0 >/dev/null; sleep 0.28; "
              "uinput -M -m 1592 400 -c 0 >/dev/null; sleep 0.41")
        frames.extend(frame_times(log(), start, end))
        status = shell(f"grep -E 'VmRSS|VmHWM' /proc/{pid}/status")
        memory = {k: int(v) / 1024 for k, v in re.findall(r"(VmRSS|VmHWM):\s+(\d+)", status)}
        rounds += 1
        if rounds == 1 or rounds % 10 == 0:
            print(f"{rounds} 轮，{len(frames)} 帧，常驻内存 {memory['VmRSS']:.1f} MiB", flush=True)

    check_window()
    frames.sort()
    print(f"运行 {time.monotonic() - started:.1f} 秒，{rounds} 轮，{rounds * 16} 次滚轮输入，"
          f"{restores} 次最小化恢复，{len(frames)} 帧，峰值内存 {memory['VmHWM']:.1f} MiB")
    for p in (50, 95, 99, 100):
        print(f"P{p} {frames[math.ceil(len(frames) * p / 100) - 1] / 1000:.3f} ms")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--samples", action="store_true", help="在主机临时目录生成样本")
    mode.add_argument("--device", help="已准备好测试窗口的 2in1 模拟器序列号")
    parser.add_argument("--seconds", type=int, default=1800, help="测试秒数，默认 1800")
    args = parser.parse_args()
    if args.samples:
        samples()
    elif args.seconds <= 0:
        parser.error("测试秒数必须大于零")
    else:
        run(args.device, args.seconds)
