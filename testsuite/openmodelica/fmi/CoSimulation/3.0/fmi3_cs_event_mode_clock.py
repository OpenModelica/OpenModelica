"""Count the ticks of a clock, without and with Event Mode. The ticks are at the
communication points.

usage: fmi3_cs_event_mode_clock.py <fmu> <output_txt>
"""
import sys

from fmpy import simulate_fmu


def main(fmu, output):
    with open(output, "w") as f:
        for event_mode_used in [False, True]:
            r = simulate_fmu(fmu, fmi_type="CoSimulation", stop_time=1.0, output_interval=0.05,
                             use_event_mode=event_mode_used)
            n = [r["n"][r["time"] < t][-1] for t in (0.07, 0.37, 0.67, 0.97)]
            f.write("eventModeUsed=%s: n=%s\n" % (event_mode_used, ", ".join("%g" % v for v in n)))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
