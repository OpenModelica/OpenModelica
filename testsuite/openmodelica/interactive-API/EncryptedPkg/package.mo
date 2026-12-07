package EncryptedPkg
  model Secret
    parameter Real g = 1;
    Real x(start = 1, fixed = true);
  equation
    der(x) = -g*x;
    annotation(Protection(access = Access.icon));
  end Secret;

  model Test
    Secret s(g = 2);
  end Test;
end EncryptedPkg;
