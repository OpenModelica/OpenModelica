// name: InnerOuterEnclosing2
// keywords: inner, outer, lookup
// status: correct
//
// The type of a component is given with the name of an enclosing class.
//

package Metabolism
  model Mitochondria
    model Reaction
      outer Real V;
      Real y = 2*V;
    end Reaction;

    Metabolism.Mitochondria.Reaction r;
  end Mitochondria;
end Metabolism;

model InnerOuterEnclosing2
  Metabolism.Mitochondria m;
  inner Real V = 1;
end InnerOuterEnclosing2;

// Result:
// class InnerOuterEnclosing2
//   Real m.r.y = 2.0 * V;
//   Real V = 1.0;
// end InnerOuterEnclosing2;
// endResult
