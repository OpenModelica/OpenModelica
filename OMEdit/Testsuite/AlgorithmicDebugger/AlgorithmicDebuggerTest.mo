package AlgorithmicDebuggerTest
  function f
    input Real x;
    output Real y;
  protected
    Real z;
  algorithm
    z := 2 * x;
    y := z + 1;
  end f;

  model M
    Real x(start = 1, fixed = true);
  equation
    der(x) = -f(x);
    annotation(experiment(StopTime = 0.1));
  end M;
end AlgorithmicDebuggerTest;
