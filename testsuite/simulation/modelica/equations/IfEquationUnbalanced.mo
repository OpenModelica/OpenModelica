model IfEquationUnbalancedMissingElse
  Real x, y;
equation
  if x < 1.0 then
    x = time;
  elseif x >= 1.0 then
    x = 1.0;
    y = 2.0;
  end if;
end IfEquationUnbalancedMissingElse;

model IfEquationUnbalanced
  Real x, y;
equation
  if x < 1.0 then
    x = time;
  elseif x >= 1.0 then
    x = 1.0;
    y = 2.0;
  else
    x = 2 * time;
  end if;
end IfEquationUnbalanced;

model IfEquationUnbalancedElseif "Only the elseif branch has a different number of equations"
  Real x, y;
equation
  if time < 0.3 then
    x = time;
    y = 2*x;
  elseif time < 0.6 then
    y = 2.0;
  else
    y = 2*time;
    x = 3*time;
  end if;
end IfEquationUnbalancedElseif;
