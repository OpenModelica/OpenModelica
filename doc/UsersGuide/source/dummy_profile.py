#!/usr/bin/env python3
"""Put dummy values in place of the times that a run with
--profiling=blocks+html measured, and make its plots and HTML report again.
The profiler chapter then has the same output in every build of the guide.

  dummy_profile.py <prefix> <OPENMODELICAHOME>

The times are close to those of a real run of the example. Each call takes
1 us, and the plots show one call in each step.
"""

import os
import re
import struct
import subprocess
import sys

CALL = 1e-6
TIMES = {"preinitTime": 0.0005, "initTime": 0.0009, "eventTime": 0, "outputTime": 0.0012,
         "jacobianTime": 0.000005, "totalStepsTime": 0.0008, "overheadTime": 0.0003,
         "totalTime": 0.0037, "maxTime": 0.000004, "odeTime": 0.000005,
         "totalTimeProfileBlocks": 0.00002}
OTHER = 0.0001
DATE = "2000-01-01 00:00:00"


def rewrite(name, change):
  with open(name) as f:
    text = f.read()
  with open(name, "w") as f:
    f.write(change(text))


def calls(ncall):
  return int(ncall) * CALL


def xml(text):
  text = re.sub(r"<(\w*Time|time)>[^<]*</\1>", lambda m: "<%s>%.6f</%s>" % (m[1], TIMES.get(m[1], OTHER), m[1]), text)
  text = re.sub(r"<ncall>(\d+)</ncall>(\s*)<time>[^<]*</time>(\s*)<maxTime>[^<]*</maxTime>",
                lambda m: "<ncall>%s</ncall>%s<time>%.9f</time>%s<maxTime>%.9f</maxTime>"
                          % (m[1], m[2], calls(m[1]), m[3], CALL), text)
  text = re.sub(r'<calcinfo time="[^"]*" count="(\d+)"/>',
                lambda m: '<calcinfo time="%f" count="%s"/>' % (calls(m[1]), m[1]), text)
  text = re.sub(r"<odeTimeTicks>[^<]*<", "<odeTimeTicks>500<", text)
  return re.sub(r"<date>[^<]*<", "<date>%s<" % DATE, text)


def json(text):
  text = re.sub(r'"(\w*Time\w*)":[-+.0-9eE]+', lambda m: '"%s":%g' % (m[1], TIMES.get(m[1], OTHER)), text)
  text = re.sub(r'"ncall":(\d+),"time":[^,]+,"maxTime":[^,}]+',
                lambda m: '"ncall":%s,"time":%.9f,"maxTime":%.9f' % (m[1], calls(m[1]), CALL), text)
  return re.sub(r'"date":"[^"]*"', '"date":"%s"' % DATE, text)


def data(name, kind, width, record):
  """Overwrite the per-step data, records of `width` values of struct `kind`."""
  size = struct.calcsize("<" + kind)
  n = os.path.getsize(name) // (size * width)
  with open(name, "wb") as f:
    for k in range(n):
      f.write(struct.pack("<%d%s" % (width, kind), *record(k, n)))


def ranges(text):
  """A count plot has both bounds, a time plot (log scale) only the longest time."""
  text = re.sub(r"set yrange \[[^]*:]+:[^]]+\]", "set yrange [0.5:1.5]", text)
  return re.sub(r"set yrange \[\*:[^]]*\]", "set yrange [%g:%g]" % (CALL / 2, 2 * CALL), text)


prefix, omhome = sys.argv[1:3]
rewrite(prefix + "_prof.xml", xml)
rewrite(prefix + "_prof.json", json)
plt = prefix + "_prof.plt"
with open(plt) as f:
  script = f.read()
doubles = int(re.search(r'format="%(\d+)double"', script)[1])
uint32s = int(re.search(r'format="%(\d+)uint32"', script)[1])
# The time of the step, its time and the time of each function and block.
data(prefix + "_prof.realdata", "d", doubles, lambda k, n: [k / max(n - 1, 1)] + [CALL] * (doubles - 1))
data(prefix + "_prof.intdata", "I", uint32s, lambda k, n: [1] * uint32s)
rewrite(plt, ranges)
subprocess.run(["gnuplot", plt], check=True)
subprocess.run(["xsltproc", "-o", prefix + "_prof.html",
                os.path.join(omhome, "share", "omc", "scripts", "default_profiling.xsl"),
                prefix + "_prof.xml"], check=True)
