/*
 * This file is part of OpenModelica.
 *
 * Copyright (c) 1998-2026, Open Source Modelica Consortium (OSMC),
 * c/o Linköpings universitet, Department of Computer and Information Science,
 * SE-58183 Linköping, Sweden.
 *
 * All rights reserved.
 *
 * THIS PROGRAM IS PROVIDED UNDER THE TERMS OF AGPL VERSION 3 LICENSE OR
 * THIS OSMC PUBLIC LICENSE (OSMC-PL) VERSION 1.8.
 * ANY USE, REPRODUCTION OR DISTRIBUTION OF THIS PROGRAM CONSTITUTES
 * RECIPIENT'S ACCEPTANCE OF THE OSMC PUBLIC LICENSE OR THE GNU AGPL
 * VERSION 3, ACCORDING TO RECIPIENTS CHOICE.
 *
 * The OpenModelica software and the OSMC (Open Source Modelica Consortium)
 * Public License (OSMC-PL) are obtained from OSMC, either from the above
 * address, from the URLs:
 * http://www.openmodelica.org or
 * https://github.com/OpenModelica/ or
 * http://www.ida.liu.se/projects/OpenModelica,
 * and in the OpenModelica distribution.
 *
 * GNU AGPL version 3 is obtained from:
 * https://www.gnu.org/licenses/licenses.html#GPL
 *
 * This program is distributed WITHOUT ANY WARRANTY; without
 * even the implied warranty of MERCHANTABILITY or FITNESS
 * FOR A PARTICULAR PURPOSE, EXCEPT AS EXPRESSLY SET FORTH
 * IN THE BY RECIPIENT SELECTED SUBSIDIARY LICENSE CONDITIONS OF OSMC-PL.
 *
 * See the full OSMC Public License conditions for more details.
 *
 */

#include <QDebug>

#include "Element/Element.h"
#include "Plotting/VariablesWidget.h"
#include "Modeling/Model.h"

DynamicAnnotation::DynamicAnnotation() = default;

DynamicAnnotation::~DynamicAnnotation() = default;

/*!
 * \brief DynamicAnnotation::parse
 * Parses an annotation expression string and stores the expression, then either
 * calls reset or clear based on whether the parsing succeeded or not.
 */
bool DynamicAnnotation::parse(const QString &str)
{
  try {
    mExp = FlatModelica::Expression::parse(str);
    mState = mExp.isCall("DynamicSelect") ? State::Static : State::None;
    reset();
  } catch (const std::exception &e) {
    qDebug() << "Failed to parse annotation: " << str;
    qDebug() << e.what();
    clear();
    return false;
  }
  return true;
}

/*!
 * \brief DynamicAnnotation::deserialize
 * Deserialize an annotation expression json and stores the expression, then either
 * calls reset or clear based on whether the deserializing succeeded or not.
 * \param value
 * \return
 */
bool DynamicAnnotation::deserialize(const QJsonValue &value)
{
  try {
    if (value.isObject()) {
      QJsonObject valueObject = value.toObject();
      if (valueObject.contains("$error")) {
        MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, valueObject.value("$error").toString(), Helper::scriptingKind, Helper::errorLevel));
        return false;
      }
    }
    mExp.deserialize(value);
    mState = mExp.isCall("DynamicSelect") ? State::Static : State::None;
    reset();
  } catch (const std::exception &e) {
    qDebug() << "Failed to deserialize json: " << value;
    qDebug() << e.what();
    clear();
    return false;
  }
  return true;
}

/*!
 * \brief DynamicAnnotation::update
 * Evaluates the second argument for a given time point if the stored expression
 * is a DynamicSelect call, then passes the evaluated expression to the derived
 * class via fromExp. If the stored expression is not a DynamicSelect call then
 * nothing is done.
 * \param time
 * \param pModel
 * \return true if the expression was updated, otherwise false.
 */
bool DynamicAnnotation::update(double time, ModelInstance::Model *pModel)
{
  if (isDynamicSelectExpression()) {
    mState = State::Dynamic;

    FlatModelica::Expression expression;
    expression = mExp.arg(1);

    if (!expression.isNull()) {
      fromExp(evaluate_wrap_helper(&expression, pModel, true, time));
    }
    return true;
  }

  return false;
}

/*!
 * \brief DynamicAnnotation::evaluate
 * Evaluates the expression using the containing model.
 * Containing model provides the binding variable value.
 * If expression is DynamicSelect then use the static part of the expression.
 * \param pModel
 */
void DynamicAnnotation::evaluate(ModelInstance::Model *pModel)
{
  /* Avoid expression evaluation when skip expression evaluation flag is set.
   * We skip expression evaluation when we call getModelInstance for icon.
   */
  if (!MainWindow::instance()->isSkipExpressionEvaluation()) {
    FlatModelica::Expression expression;
    if (isDynamicSelectExpression()) {
      expression = mExp.arg(0);
    } else {
      expression = mExp;
    }
    if (!expression.isNull()) {
      fromExp(evaluate_wrap_helper(&expression, pModel, false, 0.0));
    }
  }
}

/*!
 * \brief DynamicAnnotation::reset
 * Calls the derived class' fromExp method with either the static or the dynamic
 * part of the stored expression. The static part is used if the expression
 * isn't using DynamicSelect or update hasn't been called, and the dynamic is
 * used if update has been called on a DynamicSelect expression.
 */
void DynamicAnnotation::reset()
{
  switch (mState) {
    case State::None:
      fromExp(mExp);
      break;

    case State::Static:
      fromExp(mExp.arg(0));
      break;

    case State::Dynamic:
      fromExp(mExp.arg(1));
      break;
  }
}

/*!
 * \brief DynamicAnnotation::resetDynamicToStatic
 * Resets from dynamic to static.
 */
void DynamicAnnotation::resetDynamicToStatic()
{
  if (mState == State::Dynamic) {
    mState = State::Static;
    reset();
  }
}

/*!
 * \brief DynamicAnnotation::isDynamicSelectExpression
 * Returns true if state is not none. DynamicSelect doesn't have state none.
 * \return
 */
bool DynamicAnnotation::isDynamicSelectExpression() const
{
  return mState != State::None;
}

/*!
 * \brief DynamicAnnotation::toQString
 * Unparses the Annotation into a string.
 * \return
 */
QString DynamicAnnotation::toQString() const
{
  return mExp.toQString();
}

/*!
 * \brief DynamicAnnotation::serialize
 * Unparses the Annotation into a JSON value.
 * \return
 */
QJsonValue DynamicAnnotation::serialize() const
{
  return mExp.serialize();
}

/*!
 * \brief DynamicAnnotation::evaluate_wrap_helper
 * Helper function for DynamicAnnotation::evaluate and DynamicAnnotation::update.
 * \param pExpression
 * \param pModel
 * \param readFromResultFileForDynamicSelect
 * \param time
 * \return
 */
FlatModelica::Expression DynamicAnnotation::evaluate_wrap_helper(FlatModelica::Expression *pExpression, ModelInstance::Model *pModel,
                                                                 bool readFromResultFileForDynamicSelect, double time)
{
  FlatModelica::Expression bindingExpression = evaluate_helper(pExpression, pModel, readFromResultFileForDynamicSelect, time, false);

  // if we fail to evaluate using binding values then try with expresison value.
  if (bindingExpression.isNull() && !readFromResultFileForDynamicSelect) {
    // qDebug() << "Using value to evaluate expression.";
    FlatModelica::Expression valueExpression = evaluate_helper(pExpression, pModel, readFromResultFileForDynamicSelect, time, true);
    // if we fail to evaluate using value then return the original expresison.
    if (valueExpression.isNull()) {
      return *pExpression;
    } else {
      // qDebug() << "valueExpression is:" << valueExpression.toQString() << valueExpression.isNull();
      return valueExpression;
    }
  } else {
    // qDebug() << "bindingExpression is:" << bindingExpression.toQString() << bindingExpression.isNull();
    return bindingExpression;
  }
}

/*!
 * \brief readArrayVariable
 * Reads the elements of a vector or a matrix, which are separate variables in the result file.
 * \param name
 * \param time
 * \return the array, or a null expression if there is no such array.
 */
static FlatModelica::Expression readArrayVariable(const QString &name, double time)
{
  auto readElements = [&](const QString &subscripts) {
    std::vector<FlatModelica::Expression> elements;
    while (true) {
      const QString element = QString("%1[%2%3]").arg(name, subscripts).arg(elements.size() + 1);
      const QPair<double, bool> value = MainWindow::instance()->getVariablesWidget()->readVariableValue(element, time, false);
      if (!value.second) {
        return elements;
      }
      elements.emplace_back(value.first);
    }
  };

  std::vector<FlatModelica::Expression> elements = readElements("");
  if (elements.empty()) {
    for (int row = 1; ; ++row) {
      std::vector<FlatModelica::Expression> columns = readElements(QString("%1,").arg(row));
      if (columns.empty()) {
        break;
      }
      elements.emplace_back(std::move(columns));
    }
  }
  return elements.empty() ? FlatModelica::Expression() : FlatModelica::Expression(std::move(elements));
}

/*!
 * \brief DynamicAnnotation::evaluate_helper
 * Helper function for DynamicAnnotation::evaluate_wrap_helper
 * \param pExpression
 * \param pModel
 * \param readFromResultFileForDynamicSelect
 * \param time - only used when readFromResultFileForDynamicSelect is true.
 * \return
 */
FlatModelica::Expression DynamicAnnotation::evaluate_helper(FlatModelica::Expression *pExpression, ModelInstance::Model *pModel,
                                                            bool readFromResultFileForDynamicSelect, double time, bool value)
{
  try {
    auto var_eval = [&](std::string name) -> FlatModelica::Expression {
      auto vname = QString::fromStdString(name);
      if (readFromResultFileForDynamicSelect) {
        QPair<double, bool> value = MainWindow::instance()->getVariablesWidget()->readVariableValue(vname, time, false);
        if (value.second) {
          return FlatModelica::Expression(value.first);
        }
        const FlatModelica::Expression array = readArrayVariable(vname, time);
        if (!array.isNull()) {
          return array;
        }
        ModelInstance::Name variableName(vname);
        const ModelInstance::Model *pCurrentModel = pModel;
        bool isProtected = false;
        for (const auto &part : variableName.getParts()) {
          if (!pCurrentModel) {
            break;
          }
          const ModelInstance::Element *pElement = pCurrentModel->lookupElement(part.getName(false));
          if (!pElement) {
            break;
          }
          if (!pElement->isPublic()) {
            isProtected = true;
            break;
          }
          pCurrentModel = pElement->getModel();
        }
        if (isProtected) {
          MainWindow::instance()->getVariablesWidget()->warnProtectedVariableNotFound(pModel->getName(), vname);
        }
      } else {
        // qDebug() << "Evaluating variable:" << vname << "from model:" << (pModel ? pModel->getName() : "null") << "using value:" << value;
        auto valueOrBindingExpression = pModel ? pModel->getVariableValueOrBinding(vname, value) : nullptr;
        if (valueOrBindingExpression) {
          return *valueOrBindingExpression;
        }
      }
      /* The name is not a variable of the model and is not in the result file. It can still
       * be a constant declared somewhere else in the library, e.g. Modelica.Constants.eps,
       * which the instance API gives us as a fully qualified name. Ask OMC for its value.
       */
      auto pConstantExpression = lookupConstant(vname);
      if (pConstantExpression) {
        return *pConstantExpression;
      }
      throw std::runtime_error(vname.toStdString() + " could not be found in "
                               + (pModel ? pModel->getName().toStdString() : std::string("the model")));
    };

    // Keep evaluating until the expression reduces to a literal. Some DynamicSelect
    // expressions (e.g. a function call that evaluates to another non-literal call)
    // never reach a literal; without a bound this recurses until the stack overflows
    // and OMEdit hangs. Loop with a depth cap and stop early if evaluation no longer
    // makes progress (a non-literal fixed point).
    const int maxIterations = 100;
    FlatModelica::Expression expression = pExpression->evaluate(var_eval);
    for (int i = 0; !value && !expression.isLiteral() && !expression.isNull() && i < maxIterations; ++i) {
      FlatModelica::Expression next = expression.evaluate(var_eval);
      if (next.toQString() == expression.toQString()) {
        // Fixed point that is not a literal: further evaluation is pointless.
        break;
      }
      expression = std::move(next);
    }
    return expression;
  } catch (const std::exception &e) {
    if (MainWindow::instance()->isDebug()) {
      qDebug() << "Failed to evaluate expression.";
      qDebug() << e.what();
    }

    return FlatModelica::Expression();
  }
}

/*!
 * \brief DynamicAnnotation::lookupConstant
 * Returns the value of a name that is not an element of the model, e.g. a constant
 * declared somewhere else in the library like Modelica.Constants.eps.
 * The values are cached since the annotation is evaluated over and over again while
 * the animation runs.
 * \param name
 * \return the value, or 0 if the name has no value.
 */
const FlatModelica::Expression *DynamicAnnotation::lookupConstant(const QString &name)
{
  auto it = mConstants.find(name);
  if (it == mConstants.end()) {
    FlatModelica::Expression expression;
    const QString value = MainWindow::instance()->getOMCProxy()->evaluateConstant(name);
    if (!value.isEmpty()) {
      try {
        expression = FlatModelica::Expression::parse(value);
      } catch (const std::exception &e) {
        if (MainWindow::instance()->isDebug()) {
          qDebug() << "Failed to parse the value of" << name << ":" << e.what();
        }
      }
    }
    it = mConstants.insert(name, expression);
  }
  return it.value().isNull() ? nullptr : &it.value();
}

void DynamicAnnotation::setExp()
{
  if (mState == State::None) {
    mExp = toExp();
  } else {
    mExp.setArg(0, toExp());
  }
}
