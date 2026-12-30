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

/*
 * @author Adeel Asghar <adeel.asghar@liu.se>
 */

#include "Modeling/ModelWidgetContainer.h"
#include "MainWindow.h"
#include "LibraryTreeWidget.h"
#include "ElementTreeWidget.h"
#include "ItemDelegate.h"
#include "Options/OptionsDialog.h"
#include "MessagesWidget.h"
#include "DocumentationWidget.h"
#include "Annotations/ShapePropertiesDialog.h"
#include "Element/ElementProperties.h"
#include "Commands.h"
#include "Options/NotificationsDialog.h"
#include "ModelicaClassDialog.h"
#include "OMS/OMSProxy.h"
#include "OMS/ModelDialog.h"
#include "OMS/SystemSimulationInformationDialog.h"
#include "Util/ResourceCache.h"
#include "Util/Style.h"
#include "Util/NavigationManager.h"
#include "Plotting/PlotWindowContainer.h"
#include "Util/NetworkAccessManager.h"
#include "QuickInsertWidget.h"

#include <QApplication>
#include <QNetworkReply>
#include <QMessageBox>
#include <QMenu>
#include <QMenuBar>
#include <QGraphicsDropShadowEffect>
#include <QButtonGroup>
#include <QDockWidget>
#include <QPrinter>
#include <QPrintDialog>
#include <QDesktopServices>
#include <QClipboard>
#include <QTimer>
#include <QToolButton>
#include <QStringBuilder>

#include <algorithm>

const QString cutCopyPasteComponentsConnectionsFormat("application/OMEdit.cut-copy-paste-components-connections");
const QString cutCopyPasteComponentsFormat("application/OMEdit.cut-copy-paste-components");
const QString cutCopyPasteConnectionsFormat("application/OMEdit.cut-copy-paste-connections");
const QString cutCopyPasteShapesFormat("application/OMEdit.cut-copy-paste-shapes");
const QString cutCopyPasteShapesOMCFormat("application/OMEdit.cut-copy-paste-shapes-omc");

ModelInfo::ModelInfo()
{
  mName = "";
  mIconElementsList.clear();
  mDiagramElementsList.clear();
  mConnectionsList.clear();
  mTransitionsList.clear();
  mInitialStatesList.clear();
}

Element* ModelInfo::getIconElement(const QString &name) const
{
  foreach (Element *pElement, mIconElementsList) {
    if (pElement->getName().compare(name) == 0) {
      return pElement;
    }
  }
  return 0;
}

Element* ModelInfo::getDiagramElement(const QString &name) const
{
  foreach (Element *pElement, mDiagramElementsList) {
    if (pElement->getName().compare(name) == 0) {
      return pElement;
    }
  }
  return 0;
}

LineAnnotation* ModelInfo::getConnection(const QString &startElementName, const QString &endElementName) const
{
  foreach (LineAnnotation *pConnectionLineAnnotation, mConnectionsList) {
    if ((pConnectionLineAnnotation->getStartElementName().compare(startElementName) == 0) && (pConnectionLineAnnotation->getEndElementName().compare(endElementName) == 0)) {
      return pConnectionLineAnnotation;
    }
  }
  return 0;
}

/*!
 * \class GraphicsScene
 * \brief The GraphicsScene class is a container for graphical components in a simulationmodel.
 */
/*!
 * \brief GraphicsScene::GraphicsScene
 * \param viewType
 * \param pModelWidget
 */
GraphicsScene::GraphicsScene(StringHandler::ViewType viewType, ModelWidget *pModelWidget)
  : QGraphicsScene(pModelWidget), mViewType(viewType)
{
  mpModelWidget = pModelWidget;
  connect(this, &QGraphicsScene::selectionChanged, mpModelWidget, &ModelWidget::updatePositionLabel);
}

/*!
 * \class GraphicsView
 * \brief The GraphicsView class is a class which display the content of a scene of components.
 */
/*!
 * \brief GraphicsView::GraphicsView
 * \param viewType
 * \param pModelWidget
 * \param visualizationView
 */
GraphicsView::GraphicsView(StringHandler::ViewType viewType, ModelWidget *pModelWidget)
  : QGraphicsView(pModelWidget), mViewType(viewType), mSkipBackground(false), mContextMenuStartPosition(QPointF(0, 0)),
    mContextMenuStartPositionValid(false)
{
  setIsVisualizationView(false);
  setRenderHint(QPainter::SmoothPixmapTransform);
  setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
  setVerticalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
  setFrameShape(QFrame::StyledPanel);
  setDragMode(QGraphicsView::RubberBandDrag);
  setAcceptDrops(true);
  setViewportUpdateMode(QGraphicsView::FullViewportUpdate);
  setMouseTracking(true);
  mpModelWidget = pModelWidget;
  setExtentRectangle(mCoordinateSystem.getExtentRectangle(), true);
  scale(1.0, -1.0);     // invert the drawing area.
  setIsCustomScale(false);
  setAddClassAnnotationNeeded(false);
  setIsCreatingConnection(false);
  setIsCreatingTransition(false);
  mIsCreatingLineShape = false;
  mIsCreatingPolygonShape = false;
  mIsCreatingRectangleShape = false;
  mIsCreatingEllipseShape = false;
  mIsCreatingTextShape = false;
  mIsCreatingBitmapShape = false;
  mIsPanning = false;
  mLastMouseEventPos = QPoint(0, 0);
  mLastMouseScenePosition = QPoint(0, 0);
  mHasLastMouseScenePosition = false;
  mpClickedComponent = 0;
  mpClickedState = 0;
  setIsMovingComponentsAndShapes(false);
  setRenderingLibraryPixmap(false);
  mElementsList.clear();
  mOutOfSceneElementsList.clear();
  mConnectionsList.clear();
  mOutOfSceneConnectionsList.clear();
  mTransitionsList.clear();
  mOutOfSceneTransitionsList.clear();
  mInitialStatesList.clear();
  mOutOfSceneInitialStatesList.clear();
  mShapesList.clear();
  mOutOfSceneShapesList.clear();
  mInheritedElementsList.clear();
  mInheritedConnectionsList.clear();
  mInheritedTransitionsList.clear();
  mInheritedInitialStatesList.clear();
  mInheritedShapesList.clear();
  mpConnectionLineAnnotation = 0;
  mpTransitionLineAnnotation = 0;
  mpLineShapeAnnotation = 0;
  mpPolygonShapeAnnotation = 0;
  mpRectangleShapeAnnotation = 0;
  mpEllipseShapeAnnotation = 0;
  mpTextShapeAnnotation = 0;
  mpErrorTextShapeAnnotation = 0;
  mpBitmapShapeAnnotation = 0;
  createActions();
  mAllItems.clear();
}

GraphicsView::~GraphicsView()
{
  /* When the scene is deleted it will delete all the items inside it.
   * We need to delete the items that are not part of the scene.
   */
  foreach (Element *pElement, mOutOfSceneElementsList) {
    delete pElement->getOriginItem();
    delete pElement->getBottomLeftResizerItem();
    delete pElement->getTopLeftResizerItem();
    delete pElement->getTopRightResizerItem();
    delete pElement->getBottomRightResizerItem();
    delete pElement;
  }

  foreach (LineAnnotation *pConnectionLineAnnotation, mOutOfSceneConnectionsList) {
    delete pConnectionLineAnnotation;
  }

  foreach (LineAnnotation *pTransitionLineAnnotation, mOutOfSceneTransitionsList) {
    delete pTransitionLineAnnotation;
  }

  foreach (LineAnnotation *pInitialStateLineAnnotation, mOutOfSceneInitialStatesList) {
    delete pInitialStateLineAnnotation;
  }

  foreach (ShapeAnnotation *pShapeAnnotation, mOutOfSceneShapesList) {
    delete pShapeAnnotation;
  }
}

/*!
 * \brief GraphicsView::resetCoordinateSystem
 * Resets the coordinate system
 */
void GraphicsView::resetCoordinateSystem()
{
  mCoordinateSystem = ModelInstance::CoordinateSystem();
  mMergedCoordinateSystem = mCoordinateSystem;
}

void GraphicsView::setIsVisualizationView(bool visualizationView)
{
  setItemsFlags(!visualizationView);
  mVisualizationView = visualizationView;
}

/*!
 * \brief GraphicsView::drawCoordinateSystem
 * Draws the coordinate system.
 */
void GraphicsView::drawCoordinateSystem(bool openingModel)
{
  if (isIconView() && mpModelWidget->getLibraryTreeItem()->getAccess() >= LibraryTreeItem::icon) {
    mCoordinateSystem = mpModelWidget->getModelInstance()->getAnnotation()->getIconAnnotation()->mCoordinateSystem;
    mMergedCoordinateSystem = mpModelWidget->getModelInstance()->mMergedIconCoordinateSystem;
    setExtentRectangle(mMergedCoordinateSystem.getExtentRectangle(), openingModel);
  } else if (isDiagramView() && mpModelWidget->getLibraryTreeItem()->getAccess() >= LibraryTreeItem::diagram) {
    mCoordinateSystem = mpModelWidget->getModelInstance()->getAnnotation()->getDiagramAnnotation()->mCoordinateSystem;
    mMergedCoordinateSystem = mpModelWidget->getModelInstance()->mMergedDiagramCoordinateSystem;
    setExtentRectangle(mMergedCoordinateSystem.getExtentRectangle(), openingModel);
  }
}

/*!
 * \brief GraphicsView::drawShapes
 * Draws the shapes of the model.
 * \param pModelInstance
 * \param inhertied
 * \param openingModel
 */
void GraphicsView::drawShapes(ModelInstance::Model *pModelInstance, bool inhertied, bool openingModel)
{
  QVector<ModelInstance::Shape*> shapes;
  ModelInstance::Extend *pExtendModel = 0;
  if (inhertied) {
    pExtendModel = pModelInstance->getParentExtend();
  }
  if (isIconView() && mpModelWidget->getLibraryTreeItem()->getAccess() >= LibraryTreeItem::icon) {
    if (!(pExtendModel && !pExtendModel->getIconDiagramMapPrimitivesVisible(true))) {
      shapes = pModelInstance->getAnnotation()->getIconAnnotation()->getGraphics();
    }
  } else if (isDiagramView() && mpModelWidget->getLibraryTreeItem()->getAccess() >= LibraryTreeItem::diagram) {
    if (!(pExtendModel && !pExtendModel->getIconDiagramMapPrimitivesVisible(false))) {
      shapes = pModelInstance->getAnnotation()->getDiagramAnnotation()->getGraphics();
    }
  }

  // if inherited or openingModel then simply draw new shapes.
  if (inhertied || openingModel) {
    foreach (auto shape, shapes) {
      ShapeAnnotation *pShapeAnnotation = 0;
      if (ModelInstance::Line *pLine = dynamic_cast<ModelInstance::Line*>(shape)) {
        pShapeAnnotation = new LineAnnotation(pLine, inhertied, this);
      } else if (ModelInstance::Polygon *pPolygon = dynamic_cast<ModelInstance::Polygon*>(shape)) {
        pShapeAnnotation = new PolygonAnnotation(pPolygon, inhertied, this);
      } else if (ModelInstance::Rectangle *pRectangle = dynamic_cast<ModelInstance::Rectangle*>(shape)) {
        pShapeAnnotation = new RectangleAnnotation(pRectangle, inhertied, this);
      } else if (ModelInstance::Ellipse *pEllipse = dynamic_cast<ModelInstance::Ellipse*>(shape)) {
        pShapeAnnotation = new EllipseAnnotation(pEllipse, inhertied, this);
      } else if (ModelInstance::Text *pText = dynamic_cast<ModelInstance::Text*>(shape)) {
        pShapeAnnotation = new TextAnnotation(pText, inhertied, this);
      } else if (ModelInstance::Bitmap *pBitmap = dynamic_cast<ModelInstance::Bitmap*>(shape)) {
        pShapeAnnotation = new BitmapAnnotation(pBitmap, mpModelWidget->getLibraryTreeItem()->mClassInformation.fileName, inhertied, this);
      }

      if (pShapeAnnotation) {
        pShapeAnnotation->drawCornerItems();
        pShapeAnnotation->setCornerItemsActiveOrPassive();
        pShapeAnnotation->applyTransformation();
        if (pShapeAnnotation->isInheritedShape()) {
          addInheritedShapeToList(pShapeAnnotation);
        } else {
          addShapeToList(pShapeAnnotation, -1);
        }
        addItem(pShapeAnnotation);
        addItem(pShapeAnnotation->getOriginItem());
      }
    }
  } else { // if we are updating the model then update the existing shapes.
    if (mShapesList.size() == shapes.size()) {
      for (int i = 0; i < mShapesList.size(); ++i) {
        if (LineAnnotation *pLineAnnotation = dynamic_cast<LineAnnotation*>(mShapesList.at(i))) {
          pLineAnnotation->setLine(dynamic_cast<ModelInstance::Line*>(shapes.at(i)));
        } else if (PolygonAnnotation *pPolygonAnnotation = dynamic_cast<PolygonAnnotation*>(mShapesList.at(i))) {
          pPolygonAnnotation->setPolygon(dynamic_cast<ModelInstance::Polygon*>(shapes.at(i)));
        } else if (RectangleAnnotation *pRectangleAnnotation = dynamic_cast<RectangleAnnotation*>(mShapesList.at(i))) {
          pRectangleAnnotation->setRectangle(dynamic_cast<ModelInstance::Rectangle*>(shapes.at(i)));
        } else if (EllipseAnnotation *pEllipseAnnotation = dynamic_cast<EllipseAnnotation*>(mShapesList.at(i))) {
          pEllipseAnnotation->setEllipse(dynamic_cast<ModelInstance::Ellipse*>(shapes.at(i)));
        } else if (TextAnnotation *pTextAnnotation = dynamic_cast<TextAnnotation*>(mShapesList.at(i))) {
          pTextAnnotation->setText(dynamic_cast<ModelInstance::Text*>(shapes.at(i)));
        } else if (BitmapAnnotation *pBitmapAnnotation = dynamic_cast<BitmapAnnotation*>(mShapesList.at(i))) {
          pBitmapAnnotation->setBitmap(dynamic_cast<ModelInstance::Bitmap*>(shapes.at(i)));
        }
        mShapesList.at(i)->parseShapeAnnotation();
        mShapesList.at(i)->updateCornerItems();
        mShapesList.at(i)->setCornerItemsActiveOrPassive();
        mShapesList.at(i)->applyTransformation();
        // remove and add the shape to keep the correct order of shapes.
        removeItem(mShapesList.at(i));
        removeItem(mShapesList.at(i)->getOriginItem());
        addItem(mShapesList.at(i));
        addItem(mShapesList.at(i)->getOriginItem());
      }
    }
  }
}

/*!
 * \brief GraphicsView::drawElements
 * This function is only called for Diagram layer.
 * Draws the elements. If element is a connector then it is also drawn on the icon layer.
 * \param pModelInstance
 * \param inherited
 * \param modelInfo
 */
void GraphicsView::drawElements(ModelInstance::Model *pModelInstance, bool inherited, const ModelInfo &modelInfo)
{
  // We use access.icon so we can draw the public interface i.e., parameters, constants, inputs, outputs and connectors.
  if (mpModelWidget->getLibraryTreeItem()->getAccess() >= LibraryTreeItem::icon && isDiagramView()) {
    QVector<ModelInstance::Element*> elements = pModelInstance->getElements();
    int elementIndex = -1, connectorIndex = -1;
    for (int i = 0; i < elements.size(); ++i) {
      auto pModelInstanceElement = elements.at(i);
      if (pModelInstanceElement->isComponent() && pModelInstanceElement->getModel()) {
        auto pModelInstanceComponent = dynamic_cast<ModelInstance::Component*>(pModelInstanceElement);
        elementIndex++;
        if (pModelInstanceComponent->isConnector()) {
          connectorIndex++;
        }
        if (modelInfo.mDiagramElementsList.isEmpty() || inherited) {
          addElementToView(pModelInstanceComponent, inherited, false, false, QPointF(0, 0), "", false);
        } else { // update case
          GraphicsView *pIconGraphicsView = mpModelWidget->getIconGraphicsView();
          GraphicsView *pDiagramGraphicsView = mpModelWidget->getDiagramGraphicsView();
          if (elementIndex < modelInfo.mDiagramElementsList.size()) {
            Element *pDiagramElement = modelInfo.mDiagramElementsList.at(elementIndex);
            if (pDiagramElement) {
              pDiagramElement->setModelComponent(pModelInstanceComponent);
              pDiagramElement->reDrawElement();
              pDiagramGraphicsView->addElementItem(pDiagramElement);
              pDiagramGraphicsView->addElementToList(pDiagramElement);
              pDiagramGraphicsView->deleteElementFromOutOfSceneList(pDiagramElement);
              if (showOnlyPublicInterface()) {
                pDiagramElement->setVisible(pModelInstanceComponent->isPublicInterface());
              }
              if (pModelInstanceComponent->isConnector() && connectorIndex < modelInfo.mIconElementsList.size()) {
                Element *pIconElement = modelInfo.mIconElementsList.at(connectorIndex);
                if (pIconElement) {
                  pIconElement->setModelComponent(pModelInstanceComponent);
                  pIconElement->reDrawElement();
                  pIconGraphicsView->addElementItem(pIconElement);
                  pIconGraphicsView->addElementToList(pIconElement);
                  pIconGraphicsView->deleteElementFromOutOfSceneList(pIconElement);
                  pIconElement->setVisible(pModelInstanceComponent->isPublic());
                }
              }
            }
          } else {
            qDebug() << "Got an element from getModelInstance that is not handled." << pModelInstanceElement->toString();
          }
        }
      }
    }
  }
}

/*!
 * \brief GraphicsView::showOnlyPublicInterface
 * Returns true if the view is diagram view and the access is documentation or lower.
 * \return
 */
bool GraphicsView::showOnlyPublicInterface() const
{
  return isDiagramView() && mpModelWidget->getLibraryTreeItem() && mpModelWidget->getLibraryTreeItem()->getAccess() <= LibraryTreeItem::documentation;
}

/*!
 * \brief GraphicsView::drawConnections
 * Draws the connections.
 * \param pModelInstance
 * \param inherited
 * \param modelInfo
 */
void GraphicsView::drawConnections(ModelInstance::Model *pModelInstance, bool inherited, const ModelInfo &modelInfo)
{
  mpModelWidget->detectMultipleDeclarations();
  // We use access.diagram so we can draw connections.
  if (mpModelWidget->getLibraryTreeItem()->getAccess() >= LibraryTreeItem::diagram && isDiagramView()) {
    int modelInfoIndex = -1;
    QVector<ModelInstance::Connection*> connections = pModelInstance->getConnections();
    for (int i = 0; i < connections.size(); ++i) {
      auto pConnection = connections.at(i);
      // if connection is valid and has line annotation
      if (pConnection->getStartConnector() && pConnection->getEndConnector() && pConnection->getAnnotation()->getLine()
          && !connectionExists(pConnection->getStartConnector()->getName(), pConnection->getEndConnector()->getName(), inherited)) {
        // get start and end elements
        auto pStartConnectorElement = getConnectorElement(pConnection->getStartConnector());
        // show error message if start element is not found.
        if (!pStartConnectorElement) {
          MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
            GUIMessages::getMessage(GUIMessages::UNABLE_FIND_COMPONENT_IN_CONNECTION_NEW)
              .arg(pConnection->getStartConnector()->getName()).arg(pConnection->toString())
              .arg(mpModelWidget->getLibraryTreeItem()->getNameStructure()), Helper::scriptingKind, Helper::errorLevel));
          continue;
        }

        auto pEndConnectorElement = getConnectorElement(pConnection->getEndConnector());
        // show error message if end element is not found.
        if (!pEndConnectorElement) {
          MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
            GUIMessages::getMessage(GUIMessages::UNABLE_FIND_COMPONENT_IN_CONNECTION_NEW)
              .arg(pConnection->getEndConnector()->getName()).arg(pConnection->toString())
              .arg(mpModelWidget->getLibraryTreeItem()->getNameStructure()), Helper::scriptingKind, Helper::errorLevel));
          continue;
        }

        modelInfoIndex++;
        if (modelInfo.mConnectionsList.isEmpty() || inherited) {
          LineAnnotation *pConnectionLineAnnotation = new LineAnnotation(pConnection, pStartConnectorElement, pEndConnectorElement, inherited, this);
          addConnectionToView(pConnectionLineAnnotation, inherited);
        } else { // update case
          if (modelInfoIndex < modelInfo.mConnectionsList.size()) {
            LineAnnotation *pConnectionLineAnnotation = modelInfo.mConnectionsList.at(modelInfoIndex);
            if (pConnectionLineAnnotation) {
              pConnectionLineAnnotation->setStartElement(pStartConnectorElement);
              pConnectionLineAnnotation->setStartElementName(pConnection->getStartConnector()->getName());
              pConnectionLineAnnotation->setEndElement(pEndConnectorElement);
              pConnectionLineAnnotation->setEndElementName(pConnection->getEndConnector()->getName());
              pConnectionLineAnnotation->setLine(pConnection->getAnnotation()->getLine());
              pConnectionLineAnnotation->parseShapeAnnotation();
              pConnectionLineAnnotation->updateCornerItems();
              addConnectionDetails(pConnectionLineAnnotation);
              addItem(pConnectionLineAnnotation);
              addConnectionToList(pConnectionLineAnnotation);
              deleteConnectionFromOutOfSceneList(pConnectionLineAnnotation);
            }
          } else {
            qDebug() << "Got a connection from getModelInstance that is not handled." << pConnection->toString();
          }
        }
      }
    }
  }
}

/*!
 * \brief GraphicsView::drawTransitions
 * Draws the transitions.
 * \param pModelInstance
 * \param inherited
 * \param modelInfo
 */
void GraphicsView::drawTransitions(ModelInstance::Model *pModelInstance, bool inherited, const ModelInfo &modelInfo)
{
  // We use access.diagram so we can draw transitions.
  if (mpModelWidget->getLibraryTreeItem()->getAccess() >= LibraryTreeItem::diagram && isDiagramView()) {
    int modelInfoIndex = -1;
    QVector<ModelInstance::Transition*> transitions = pModelInstance->getTransitions();
    /* omc finds a transition by the text of its condition when we update or delete it.
     * The text of the expression in the instance JSON can be different, for example 2.5 and 2.50.
     */
    if (!transitions.isEmpty() && !inherited) {
      const QList<QList<QString> > transitionsList = MainWindow::instance()->getOMCProxy()->getTransitions(pModelInstance->getName());
      for (auto pTransition : transitions) {
        for (const auto &transition : transitionsList) {
          if (pTransition->getStartConnector() && pTransition->getStartConnector()->getName() == transition.value(0)
              && pTransition->getEndConnector() && pTransition->getEndConnector()->getName() == transition.value(1)
              && pTransition->getPriority() == transition.value(6).toInt()) {
            pTransition->setCondition(transition.at(2));
          }
        }
      }
    }
    for (int i = 0; i < transitions.size(); ++i) {
      auto pTransition = transitions.at(i);
      // if transition is valid and has line annotation
      if (pTransition->getStartConnector() && pTransition->getEndConnector() && pTransition->getAnnotation()->getLine()) {
        // get start element
        Element *pStartElement = getElementObject(pTransition->getStartConnector()->getName());
        // show error message if start element is not found.
        if (!pStartElement) {
          MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                                GUIMessages::getMessage(GUIMessages::UNABLE_FIND_COMPONENT_IN_TRANSITION_NEW)
                                                                .arg(pTransition->getStartConnector()->getName()).arg(pTransition->toString())
                                                                .arg(mpModelWidget->getLibraryTreeItem()->getNameStructure()),
                                                                Helper::scriptingKind, Helper::errorLevel));
          continue;
        }
        // get end element
        Element *pEndElement = getElementObject(pTransition->getEndConnector()->getName());
        // show error message if end element is not found.

        if (!pEndElement) {
          MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                                GUIMessages::getMessage(GUIMessages::UNABLE_FIND_COMPONENT_IN_TRANSITION_NEW)
                                                                .arg(pTransition->getEndConnector()->getName()).arg(pTransition->toString())
                                                                .arg(mpModelWidget->getLibraryTreeItem()->getNameStructure()),
                                                                Helper::scriptingKind, Helper::errorLevel));
          continue;
        }

        modelInfoIndex++;
        if (modelInfo.mTransitionsList.isEmpty() || inherited) {
          LineAnnotation *pTransitionLineAnnotation = new LineAnnotation(pTransition, pStartElement, pEndElement, inherited, this);
          addTransitionToView(pTransitionLineAnnotation, inherited);
        } else { // update case
          if (modelInfoIndex < modelInfo.mTransitionsList.size()) {
            LineAnnotation *pTransitionLineAnnotation = modelInfo.mTransitionsList.at(modelInfoIndex);
            if (pTransitionLineAnnotation) {
              pTransitionLineAnnotation->setStartElement(pStartElement);
              pTransitionLineAnnotation->setStartElementName(pTransition->getStartConnector()->getName());
              pTransitionLineAnnotation->setEndElement(pEndElement);
              pTransitionLineAnnotation->setEndElementName(pTransition->getEndConnector()->getName());
              pTransitionLineAnnotation->setLine(pTransition->getAnnotation()->getLine());
              pTransitionLineAnnotation->setProperties(pTransition->getCondition(), pTransition->getImmediate(), pTransition->getReset(),
                                                       pTransition->getSynchronize(), pTransition->getPriority());
              pTransitionLineAnnotation->updateTransistion();
              addConnectionDetails(pTransitionLineAnnotation);
              addItem(pTransitionLineAnnotation);
              addTransitionToList(pTransitionLineAnnotation);
              deleteTransitionFromOutOfSceneList(pTransitionLineAnnotation);
            }
          }
        }
      }
    }
  }
}

/*!
 * \brief GraphicsView::drawInitialStates
 * Draws the initial states.
 * \param pModelInstance
 * \param inherited
 * \param modelInfo
 */
void GraphicsView::drawInitialStates(ModelInstance::Model *pModelInstance, bool inherited, const ModelInfo &modelInfo)
{
  // We use access.diagram so we can draw initial states.
  if (mpModelWidget->getLibraryTreeItem()->getAccess() >= LibraryTreeItem::diagram && isDiagramView()) {
    int modelInfoIndex = -1;
    QVector<ModelInstance::InitialState*> initialStates = pModelInstance->getInitialStates();
    for (int i = 0; i < initialStates.size(); ++i) {
      auto pInitialState = initialStates.at(i);
      // if initialState is valid and has line annotation
      if (pInitialState->getStartConnector() && pInitialState->getAnnotation()->getLine()) {
        // get start element
        Element *pStartElement = getElementObject(pInitialState->getStartConnector()->getName());
        // show error message if start element is not found.
        if (!pStartElement) {
          MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                                GUIMessages::getMessage(GUIMessages::UNABLE_FIND_COMPONENT_IN_INITIALSTATE_NEW)
                                                                .arg(pInitialState->getStartConnector()->getName()).arg(pInitialState->toString())
                                                                .arg(mpModelWidget->getLibraryTreeItem()->getNameStructure()),
                                                                Helper::scriptingKind, Helper::errorLevel));
          continue;
        }

        modelInfoIndex++;
        if (modelInfo.mInitialStatesList.isEmpty() || inherited) {
          LineAnnotation *pInitialStateLineAnnotation = new LineAnnotation(pInitialState, pStartElement, inherited, this);
          addInitialStateToView(pInitialStateLineAnnotation, inherited);
        } else { // update case
          if (modelInfoIndex < modelInfo.mInitialStatesList.size()) {
            LineAnnotation *pInitialStateLineAnnotation = modelInfo.mInitialStatesList.at(modelInfoIndex);
            if (pInitialStateLineAnnotation) {
              pInitialStateLineAnnotation->setStartElement(pStartElement);
              pInitialStateLineAnnotation->setStartElementName(pInitialState->getStartConnector()->getName());
              pInitialStateLineAnnotation->setLine(pInitialState->getAnnotation()->getLine());
              addConnectionDetails(pInitialStateLineAnnotation);
              addItem(pInitialStateLineAnnotation);
              addInitialStateToList(pInitialStateLineAnnotation);
              deleteInitialStateFromOutOfSceneList(pInitialStateLineAnnotation);
            }
          }
        }
      }
    }
  }
}

/*!
 * \brief GraphicsView::handleCollidingConnections
 * Detect the colliding connections for the diagram view.
 */
void GraphicsView::handleCollidingConnections()
{
  // First clear the colliding connector elements and connections.
  QList<LineAnnotation*> connections = mInheritedConnectionsList;
  connections.append(mConnectionsList);
  foreach (LineAnnotation *pConnectionLineAnnotation, connections) {
    pConnectionLineAnnotation->clearCollidingConnections();
  }

  /* Find the connection sets, each one is identified by the name of one of its connectors.
   * We have array elements as connectors so we use the names and not the pointers of the elements.
   */
  QHash<QString, QString> parents;
  auto connectionSet = [&parents](QString name) {
    while (parents.contains(name)) {
      name = parents.value(name);
    }
    return name;
  };
  foreach (LineAnnotation *pConnectionLineAnnotation, connections) {
    const QString start = connectionSet(pConnectionLineAnnotation->getStartElementName());
    const QString end = connectionSet(pConnectionLineAnnotation->getEndElementName());
    if (start != end) {
      parents.insert(start, end);
    }
  }
  foreach (LineAnnotation *pConnectionLineAnnotation, connections) {
    pConnectionLineAnnotation->setConnectionSet(connectionSet(pConnectionLineAnnotation->getStartElementName()));
  }

  foreach (LineAnnotation *pConnectionLineAnnotation, connections) {
    pConnectionLineAnnotation->handleCollidingConnections();
  }
}

bool GraphicsView::isCreatingShape()
{
  return isCreatingLineShape() ||
      isCreatingPolygonShape() ||
      isCreatingRectangleShape() ||
      isCreatingEllipseShape() ||
      isCreatingBitmapShape() ||
      isCreatingTextShape();
}

/*!
 * \brief GraphicsView::setExtentRectangle
 * Increases the size of the extent rectangle by 25%.
 * \param rectangle
 * \param openingModel
 */
void GraphicsView::setExtentRectangle(const QRectF rectangle, bool openingModel)
{
  /* Use a very large scene rect so the user can pan/scroll freely beyond the model extent.
   * The scrollbars are hidden but their values are still used for panning and mouse wheel scrolling.
   * A large scene rect ensures the scrollbar range is large enough for infinite-feel navigation.
   */
  const qreal sceneSize = 100000.0;
  QPointF center = rectangle.center();
  QRectF sceneRectangle(center.x() - sceneSize, center.y() - sceneSize, sceneSize * 2, sceneSize * 2);
  if (openingModel) {
    setSceneRect(sceneRectangle);
  } else {
    updateSceneRect(sceneRectangle);
  }
  viewport()->update();
  updateGeometry();
}

void GraphicsView::setIsCreatingConnection(const bool enable)
{
  mIsCreatingConnection = enable;
  setIsCreatingPrologue(enable);
}

void GraphicsView::setIsCreatingTransition(const bool enable)
{
  mIsCreatingTransition = enable;
  setIsCreatingPrologue(enable);
}

void GraphicsView::setIsCreatingLineShape(const bool enable)
{
  mIsCreatingLineShape = enable;
  setIsCreatingPrologue(enable);
  updateUndoRedoActions(enable);
}

void GraphicsView::setIsCreatingPolygonShape(const bool enable)
{
  mIsCreatingPolygonShape = enable;
  setIsCreatingPrologue(enable);
  updateUndoRedoActions(enable);
}

void GraphicsView::setIsCreatingRectangleShape(const bool enable)
{
  mIsCreatingRectangleShape = enable;
  setIsCreatingPrologue(enable);
  updateUndoRedoActions(enable);
}

void GraphicsView::setIsCreatingEllipseShape(const bool enable)
{
  mIsCreatingEllipseShape = enable;
  setIsCreatingPrologue(enable);
  updateUndoRedoActions(enable);
}

void GraphicsView::setIsCreatingTextShape(const bool enable)
{
  mIsCreatingTextShape = enable;
  setIsCreatingPrologue(enable);
  updateUndoRedoActions(enable);
}

void GraphicsView::setIsCreatingBitmapShape(const bool enable)
{
  mIsCreatingBitmapShape = enable;
  setIsCreatingPrologue(enable);
  updateUndoRedoActions(enable);
}

void GraphicsView::setIsCreatingPrologue(const bool enable)
{
  setDragModeInternal(enable);
  setItemsFlags(!enable);
}

void GraphicsView::setIsPanning(const bool enable)
{
  mIsPanning = enable;
  setDragModeInternal(enable, true);
  setItemsFlags(!enable);
}

void GraphicsView::setDragModeInternal(bool enable, bool updateCursor)
{
  if (enable) {
    setDragMode(QGraphicsView::NoDrag);
    if (updateCursor) {
      viewport()->setCursor(Qt::ClosedHandCursor);
    }
  } else {
    setDragMode(QGraphicsView::RubberBandDrag);
    if (updateCursor) {
      viewport()->unsetCursor();
    }
  }
}

void GraphicsView::setItemsFlags(bool enable)
{
  // set components, shapes and connection flags accordingly
  foreach (Element *pElement, mElementsList) {
    pElement->setElementFlags(enable);
  }
  foreach (ShapeAnnotation *pShapeAnnotation, mShapesList){
    pShapeAnnotation->setShapeFlags(enable);
  }
  foreach (LineAnnotation *pConnectionLineAnnotation, mConnectionsList) {
    pConnectionLineAnnotation->setShapeFlags(enable);
  }
  foreach (LineAnnotation *pTransitionLineAnnotation, mTransitionsList) {
    pTransitionLineAnnotation->setShapeFlags(enable);
  }
  foreach (LineAnnotation *pInitialStateLineAnnotation, mInitialStatesList) {
    pInitialStateLineAnnotation->setShapeFlags(enable);
  }
}

/*!
 * \brief GraphicsView::updateUndoRedoActions
 * Updates the Undo Redo actions depending shape(s) creation state.
 * \param enable
 */
void GraphicsView::updateUndoRedoActions(bool enable)
{
  if (enable) {
    MainWindow::instance()->getUndoAction()->setEnabled(!enable);
    MainWindow::instance()->getRedoAction()->setEnabled(!enable);
  } else {
    mpModelWidget->updateUndoRedoActions();
  }
}

/*!
 * \brief GraphicsView::performElementCreationChecks
 * Performs the checks like partial model, default name, inner component etc.
 * \param nameStructure
 * \param partial
 * \param name
 * \param defaultPrefix
 * \return
 */
bool GraphicsView::performElementCreationChecks(const QString &nameStructure, bool partial, QString *name, QString *defaultPrefix)
{
  MainWindow *pMainWindow = MainWindow::instance();
  OptionsDialog *pOptionsDialog = OptionsDialog::instance();
  // check if the model is partial
  if (partial) {
    if (pOptionsDialog->getNotificationsPage()->getReplaceableIfPartialCheckBox()->isChecked()) {
      NotificationsDialog *pNotificationsDialog = new NotificationsDialog(NotificationsDialog::ReplaceableIfPartial, NotificationsDialog::InformationIcon, MainWindow::instance());
      pNotificationsDialog->setNotificationLabelString(GUIMessages::getMessage(GUIMessages::MAKE_REPLACEABLE_IF_PARTIAL).arg(nameStructure));
      if (!pNotificationsDialog->exec()) {
        return false;
      }
    }
  }
  // get the model defaultComponentPrefixes
  *defaultPrefix = pMainWindow->getOMCProxy()->getDefaultComponentPrefixes(nameStructure);
  QString defaultName;
  *name = getUniqueElementName(nameStructure, *name, &defaultName);
  // Allow user to change the component name if always ask for component name settings is true.
  if (pOptionsDialog->getNotificationsPage()->getAlwaysAskForDraggedComponentName()->isChecked()) {
    ComponentNameDialog *pComponentNameDialog = new ComponentNameDialog(nameStructure, *name, this, pMainWindow);
    if (pComponentNameDialog->exec()) {
      *name = pComponentNameDialog->getComponentName();
      pComponentNameDialog->deleteLater();
    } else {
      pComponentNameDialog->deleteLater();
      return false;
    }
  }
  // if we or user has changed the default name
  if (!defaultName.isEmpty() && name->compare(defaultName) != 0) {
    // show the information to the user if we have changed the name of some inner component.
    if (defaultPrefix->contains("inner")) {
      if (pOptionsDialog->getNotificationsPage()->getInnerModelNameChangedCheckBox()->isChecked()) {
        NotificationsDialog *pNotificationsDialog = new NotificationsDialog(NotificationsDialog::InnerModelNameChanged, NotificationsDialog::InformationIcon, MainWindow::instance());
        pNotificationsDialog->setNotificationLabelString(GUIMessages::getMessage(GUIMessages::INNER_MODEL_NAME_CHANGED).arg(defaultName).arg(*name));
        if (!pNotificationsDialog->exec()) {
          return false;
        }
      }
    }
  }
  return true;
}

/*!
 * \brief GraphicsView::createModelInstanceComponent
 * Creates a Component and returns it.
 * \param pModelInstance
 * \param name
 * \param className
 * \return
 */
ModelInstance::Component *GraphicsView::createModelInstanceComponent(ModelInstance::Model *pModelInstance, const QString &name, const QString &className)
{
  /* Create a dummyOMEditClass
   * Add the component to it
   * Call getModelInstance on it
   * Use the JSON of the component and add the component to current model.
   */
  const QString dummyClass("dummyOMEditClass");
  MainWindow::instance()->getOMCProxy()->loadString("model " % dummyClass % " end " % dummyClass % ";", "<interactive>");
  MainWindow::instance()->getOMCProxy()->addComponent(name, className, dummyClass, "annotate=Placement()");
  const QJsonObject modelJSON = MainWindow::instance()->getOMCProxy()->getModelInstance(dummyClass);
  MainWindow::instance()->getOMCProxy()->deleteClass(dummyClass);
  const QJsonArray elementsArray = modelJSON.value("elements").toArray();
  /*! We need to filter the elements array and get the component we just created because getModelInstance may also contains generated inner components.
   *  See issue #15092.
   */
  QJsonArray filteredArray;
  // If there is only one element in the array then it has to be the component we created. No need to loop through the array and filter it.
  if (elementsArray.size() == 1) {
    filteredArray = elementsArray;
  } else {
    for (const QJsonValue &element : elementsArray) {
      QJsonObject obj = element.toObject();
      if (obj.value("name").toString() == name) {
        filteredArray.append(obj);
        break;
      }
    }
  }
  if (!filteredArray.isEmpty()) {
    pModelInstance->deserializeElements(filteredArray);
    QVector<ModelInstance::Element*> elements = pModelInstance->getElements();
    if (!elements.isEmpty()) {
      return dynamic_cast<ModelInstance::Component*>(elements.last());
    }
  }
  return 0;
}

/*!
 * \brief GraphicsView::createModelInstanceComponent
 * Creates a Component and returns it.
 * \param pModelInstance
 * \param name
 * \param className
 * \param isConnector
 * \return
 */
ModelInstance::Component *GraphicsView::createModelInstanceComponent(ModelInstance::Model *pModelInstance, const QString &name, const QString &className, bool isConnector)
{
  ModelInstance::Component *pComponent = new ModelInstance::Component(pModelInstance);
  pComponent->setName(name);
  pComponent->setType(className);
  /* We use getModelInstance with icon flag for bettter performance
   * This model will be updated right after this so it doesn't matter if the Component has complete model or not.
   */
  ModelInstance::Model *pModel = new ModelInstance::Model(MainWindow::instance()->getOMCProxy()->getModelInstance(className, "", "", false, true));
  pModel->setRestriction(isConnector ? "connector" : "model");
  pComponent->setModel(pModel);
  pModelInstance->addElement(pComponent);
  return pComponent;
}

bool GraphicsView::addComponent(QString className, QPointF position)
{
  MainWindow *pMainWindow = MainWindow::instance();
  LibraryTreeItem *pLibraryTreeItem = pMainWindow->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(className);
  if (!pLibraryTreeItem) {
    return false;
  }
  // Only allow drag & drop of Modelica LibraryTreeItem on a Modelica LibraryTreeItem
  if (mpModelWidget->getLibraryTreeItem()->getLibraryType() != pLibraryTreeItem->getLibraryType()) {
    QMessageBox::information(pMainWindow, QString("%1 - %2").arg(Helper::applicationName, Helper::information),
                             tr("You can only drag & drop Modelica models."), QMessageBox::Ok);
    return false;
  }
  StringHandler::ModelicaClasses type = pLibraryTreeItem->getRestriction();
  // item not to be dropped on itself; if dropping an item on itself
  if (isClassDroppedOnItself(pLibraryTreeItem)) {
    return false;
  } else {
    QString name = pLibraryTreeItem->getName();
    QString defaultPrefix = "";
    if (!performElementCreationChecks(pLibraryTreeItem->getNameStructure(), pLibraryTreeItem->isPartial(), &name, &defaultPrefix)) {
      return false;
    }
    // If dropping an item on the diagram layer. If item is a class, model, block, connector or record. then we can drop it to the graphicsview
    // If dropping an item on the icon layer. If item is a connector. then we can drop it to the graphicsview
    if ((isDiagramView() && ((type == StringHandler::Class) || (type == StringHandler::Model) || (type == StringHandler::Block) ||
                             (type == StringHandler::ExpandableConnector) || (type == StringHandler::Connector) || (type == StringHandler::Record)))
        || (isIconView() && (type == StringHandler::Connector || type == StringHandler::ExpandableConnector))) {
      ModelInfo oldModelInfo = mpModelWidget->createModelInfo();
      ModelInstance::Component *pComponent = GraphicsView::createModelInstanceComponent(mpModelWidget->getModelInstance(), name, pLibraryTreeItem->getNameStructure());
      if (pComponent) {
        addElementToView(pComponent, false, true, true, position, "", true);
        ModelInfo newModelInfo = mpModelWidget->createModelInfo();
        mpModelWidget->getUndoStack()->push(new OMCUndoCommand(mpModelWidget->getLibraryTreeItem(), oldModelInfo, newModelInfo, "Add Element", true));
        mpModelWidget->updateModelText();
      } else {
        MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, tr("Failed to add component <b>%1</b>.").arg(name),
                                                              Helper::scriptingKind, Helper::errorLevel));
      }
      return true;
    } else {
      if (isDiagramView()) {
        QMessageBox::information(pMainWindow, QString("%1 - %2").arg(Helper::applicationName, Helper::information),
                                 GUIMessages::getMessage(GUIMessages::DIAGRAM_VIEW_DROP_MSG).arg(pLibraryTreeItem->getNameStructure())
                                 .arg(StringHandler::getModelicaClassType(type)), QMessageBox::Ok);
      } else {
        QMessageBox::information(pMainWindow, QString("%1 - %2").arg(Helper::applicationName, Helper::information),
                                 GUIMessages::getMessage(GUIMessages::ICON_VIEW_DROP_MSG).arg(pLibraryTreeItem->getNameStructure())
                                 .arg(StringHandler::getModelicaClassType(type)), QMessageBox::Ok);
      }
      return false;
    }
  }
}

/*!
 * \brief GraphicsView::addElementToView
 * Adds the Element to the view and also to OMC.
 * \param pComponent
 * \param inherited
 * \param addElementToOMC
 * \param createTransformation
 * \param position
 * \param placementAnnotation
 * \param clearSelection
 */
void GraphicsView::addElementToView(ModelInstance::Component *pComponent, bool inherited, bool addElementToOMC, bool createTransformation, QPointF position,
                                    const QString &placementAnnotation, bool clearSelection)
{
  Element *pIconElement = 0;
  Element *pDiagramElement = 0;
  GraphicsView *pIconGraphicsView = mpModelWidget->getIconGraphicsView();
  GraphicsView *pDiagramGraphicsView = mpModelWidget->getDiagramGraphicsView();

  // if element is of connector type.
  if (pComponent && pComponent->isConnector()) {
    // Connector type elements exists on icon view as well
    pIconElement = new Element(pComponent, inherited, pIconGraphicsView, createTransformation, position, placementAnnotation);
  }
  pDiagramElement = new Element(pComponent, inherited, pDiagramGraphicsView, createTransformation, position, placementAnnotation);

  // if element is of connector type && containing class is Modelica type.
  if (pIconElement && pComponent->isConnector()) {
    // Connector type elements exists on icon view as well
    if (pIconElement->mTransformation.isValid() && pIconElement->mTransformation.getVisible()) {
      pIconGraphicsView->addElementItem(pIconElement);
    }
    if (pIconElement->isInheritedElement()) {
      pIconGraphicsView->addInheritedElementToList(pIconElement);
    } else {
      pIconGraphicsView->addElementToList(pIconElement);
    }
    // hide the element if it is connector and is protected
    pIconElement->setVisible(pComponent->isPublic());
  }

  if (pDiagramElement->mTransformation.isValid() && pDiagramElement->mTransformation.getVisible()) {
    pDiagramGraphicsView->addElementItem(pDiagramElement);
  }
  if (pDiagramElement->isInheritedElement()) {
    pDiagramGraphicsView->addInheritedElementToList(pDiagramElement);
  } else {
    pDiagramGraphicsView->addElementToList(pDiagramElement);
    if (addElementToOMC) {
      pDiagramGraphicsView->addElementToClass(pDiagramElement);
    }
    if (clearSelection) {
      if (isDiagramView()) {
        pDiagramGraphicsView->clearSelection(pDiagramElement);
      } else {
        pIconGraphicsView->clearSelection(pIconElement);
      }
    }
  }
  if (showOnlyPublicInterface()) {
    pDiagramElement->setVisible(pComponent->isPublicInterface());
  }
}

void GraphicsView::addElementToClass(Element *pElement)
{
  if (mpModelWidget->getLibraryTreeItem()->isModelica()) {
    // Add the component to model in OMC.
    /* Ticket:4132
     * Always send the full path so that addComponent API doesn't fail when it makes a call to getDefaultPrefixes.
     * I updated the addComponent API to make path relative.
     */
    const QString className = pElement->getClassName();
    MainWindow::instance()->getOMCProxy()->addComponent(pElement->getName(), className, mpModelWidget->getLibraryTreeItem()->getNameStructure(), pElement->getPlacementAnnotation());
    // add uses annotation
    addUsesAnnotation(className, mpModelWidget->getLibraryTreeItem()->getNameStructure(), false);
  }
}

/*!
 * \brief GraphicsView::addUsesAnnotation
 * \param insertedClassName - the name of the class that is dragged or duplicated.
 * \param containingClassName - the name of the containing class where the component is dropped or duplicated model is added.
 * \param updateParentText - update the text of the parent.
 * \param version - the version of the package. If empty, the version of the loaded package is used.
 */
void GraphicsView::addUsesAnnotation(const QString &insertedClassName, const QString &containingClassName, bool updateParentText, const QString &version)
{
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  // get the toplevel class of dragged component or duplicated model
  QString packageName = StringHandler::getFirstWordBeforeDot(insertedClassName);
  QString packageVersion = version;
  if (packageVersion.isEmpty()) {
    LibraryTreeItem *pPackageLibraryTreeItem = pLibraryTreeModel->findLibraryTreeItem(packageName);
    if (!pPackageLibraryTreeItem) {
      return;
    }
    packageVersion = pPackageLibraryTreeItem->mClassInformation.version;
  }
  // get the top level class of containing class
  QString topLevelClassName = StringHandler::getFirstWordBeforeDot(containingClassName);
  LibraryTreeItem *pTopLevelLibraryTreeItem = pLibraryTreeModel->findLibraryTreeItem(topLevelClassName);
  if (pTopLevelLibraryTreeItem) {
    // get uses annotation of the toplevel class
    QList<QList<QString > > usesAnnotation = MainWindow::instance()->getOMCProxy()->getUses(pTopLevelLibraryTreeItem->getNameStructure());
    QStringList newUsesAnnotation;
    for (int i = 0 ; i < usesAnnotation.size() ; i++) {
      if (usesAnnotation.at(i).at(0).compare(packageName) == 0) {
        return; // if the package is already in uses annotation of class then simply return without doing anything.
      } else {
        newUsesAnnotation.append(QString("%1(version=\"%2\")").arg(usesAnnotation.at(i).at(0)).arg(usesAnnotation.at(i).at(1)));
      }
    }
    // if the package has version only then add the uses annotation
    if (!packageVersion.isEmpty() &&
        // Do not add a uses-annotation to itself
        pTopLevelLibraryTreeItem->getNameStructure() != packageName) {
      newUsesAnnotation.append(QString("%1(version=\"%2\")").arg(packageName).arg(packageVersion));
      QString usesAnnotationString = QString("annotate=$annotation(uses(%1))").arg(newUsesAnnotation.join(","));
      MainWindow::instance()->getOMCProxy()->addClassAnnotation(pTopLevelLibraryTreeItem->getNameStructure(), usesAnnotationString);
      // if save folder structure then update the parent package
      if (pTopLevelLibraryTreeItem->isSaveFolderStructure() || updateParentText) {
        pLibraryTreeModel->updateLibraryTreeItemClassText(pTopLevelLibraryTreeItem);
      }
    }
  }
}

/*!
 * \brief GraphicsView::addElementItem
 * Adds the Element and its origin and resizer items to the GraphicsView.
 * \param pElement
 */
void GraphicsView::addElementItem(Element *pElement)
{
  addItem(pElement);
  addItem(pElement->getOriginItem());
  addItem(pElement->getBottomLeftResizerItem());
  addItem(pElement->getTopLeftResizerItem());
  addItem(pElement->getTopRightResizerItem());
  addItem(pElement->getBottomRightResizerItem());
}

/*!
 * \brief GraphicsView::removeElementItem
 * Removes the Element and its origin and resizer items from the GraphicsView.
 * \param pElement
 */
void GraphicsView::removeElementItem(Element *pElement)
{
  removeItem(pElement);
  removeItem(pElement->getOriginItem());
  removeItem(pElement->getBottomLeftResizerItem());
  removeItem(pElement->getTopLeftResizerItem());
  removeItem(pElement->getTopRightResizerItem());
  removeItem(pElement->getBottomRightResizerItem());
}

QString getComponentName(const QString &qualifiedComponentName)
{
  QString componentName = StringHandler::getFirstWordBeforeDot(qualifiedComponentName);
  if (componentName.contains("[")) {
    componentName = componentName.mid(0, componentName.indexOf("["));
  }
  return componentName;
}

/*!
 * \brief GraphicsView::deleteComponent
 * Delete the component and its corresponding connections from the components list and OMC.
 * \param component is the object to be deleted.
 */
void GraphicsView::deleteElement(Element *pElement)
{
  // First remove the connections associated to this element
  int i = 0;
  while(i != mConnectionsList.size()) {
    QString startComponentName = getComponentName(mConnectionsList[i]->getStartElementName());
    QString endComponentName = getComponentName(mConnectionsList[i]->getEndElementName());
    if ((startComponentName.compare(pElement->getName()) == 0) || (endComponentName.compare(pElement->getName()) == 0)) {
      deleteConnection(mConnectionsList[i]);
      i = 0;   //Restart iteration if map has changed
    } else {
      ++i;
    }
  }
  // First remove the transitions associated to this element
  i = 0;
  while(i != mTransitionsList.size()) {
    QString startComponentName = getComponentName(mTransitionsList[i]->getStartElementName());
    QString endComponentName = getComponentName(mTransitionsList[i]->getEndElementName());
    if ((startComponentName.compare(pElement->getName()) == 0) || (endComponentName.compare(pElement->getName()) == 0)) {
      deleteTransition(mTransitionsList[i]);
      i = 0;   //Restart iteration if map has changed
    } else {
      ++i;
    }
  }
  // First remove the initial state associated to this element
  i = 0;
  while(i != mInitialStatesList.size()) {
    QString startComponentName = getComponentName(mInitialStatesList[i]->getStartElementName());
    if ((startComponentName.compare(pElement->getName()) == 0)) {
      deleteInitialState(mInitialStatesList[i]);
      i = 0;   //Restart iteration if map has changed
    } else {
      ++i;
    }
  }
  pElement->setSelected(false);
  if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
    OMSProxy::instance()->omsDelete(pElement->getLibraryTreeItem()->getNameStructure());
  } else {
    if (pElement->isConnector()) {
      GraphicsView *pGraphicsView;
      if (isIconView()) {
        pGraphicsView = mpModelWidget->getDiagramGraphicsView();
      } else {
        pGraphicsView = mpModelWidget->getIconGraphicsView();
      }
      Element *pConnectorElement = pGraphicsView->getElementObject(pElement->getName());
      if (pConnectorElement) {
        pGraphicsView->removeElementItem(pConnectorElement);
        pGraphicsView->deleteElementFromList(pConnectorElement);
        pGraphicsView->addElementToOutOfSceneList(pConnectorElement);
        pConnectorElement->removeChildrenNew();
        pConnectorElement->setModelComponent(nullptr);
        pConnectorElement->setModel(nullptr);
      }
    }
    removeElementItem(pElement);
    deleteElementFromList(pElement);
    addElementToOutOfSceneList(pElement);
    deleteElementFromClass(pElement);
    pElement->removeChildrenNew();
    pElement->setModelComponent(nullptr);
    pElement->setModel(nullptr);
  }
}

/*!
 * \brief GraphicsView::deleteElementFromClass
 * Deletes the Element from class.
 * \param pElement
 */
void GraphicsView::deleteElementFromClass(Element *pElement)
{
  if (mpModelWidget && mpModelWidget->getLibraryTreeItem() && mpModelWidget->getLibraryTreeItem()->isModelica()) {
    // delete the component from OMC
    MainWindow::instance()->getOMCProxy()->deleteComponent(pElement->getName(), mpModelWidget->getLibraryTreeItem()->getNameStructure());
    /* Since we don't call getModelInstance on deleting a component so we need to update instance JSON manually by removing the component from it.
     * This is needed so the Element Browser shows the correct list of components.
     */
    if (mpModelWidget->getModelInstance()) {
      mpModelWidget->getModelInstance()->removeElement(pElement->getName());
    }
  }
}

/*!
 * \brief GraphicsView::getElementObject
 * Finds the Element
 * \param componentName
 * \return
 */
Element* GraphicsView::getElementObject(QString elementName)
{
  // look in inherited elements
  foreach (Element *pInheritedElement, mInheritedElementsList) {
    if (pInheritedElement->getName().compare(elementName) == 0) {
      return pInheritedElement;
    }
  }
  // look in elements
  foreach (Element *pElement, mElementsList) {
    if (pElement->getName().compare(elementName) == 0) {
      return pElement;
    }
  }
  return 0;
}

/*!
 * \brief GraphicsView::getElementObjectFromQualifiedName
 * Finds the Element using the qualified name.
 * \param elementQualifiedName
 * \return
 */
Element* GraphicsView::getElementObjectFromQualifiedName(QString elementQualifiedName)
{
  // look in inherited elements
  foreach (Element *pInheritedElement, mInheritedElementsList) {
    if (pInheritedElement->getModelComponent() && pInheritedElement->getModelComponent()->getQualifiedName(true).compare(elementQualifiedName) == 0) {
      return pInheritedElement;
    }
  }
  // look in elements
  foreach (Element *pElement, mElementsList) {
    if (pElement->getModelComponent() && pElement->getModelComponent()->getQualifiedName(true).compare(elementQualifiedName) == 0) {
      return pElement;
    }
  }
  return 0;
}

/*!
 * \brief GraphicsView::getUniqueElementName
 * Checks the Element default name and returns a unique name for the element.
 * \param nameStructure
 * \param name
 * \param defaultName
 * \return
 */
QString GraphicsView::getUniqueElementName(const QString &nameStructure, const QString &name, QString *defaultName)
{
  // get the model defaultComponentName
  *defaultName = MainWindow::instance()->getOMCProxy()->getDefaultComponentName(nameStructure);
  QString newName;
  if (!defaultName->isEmpty()) {
    newName = getUniqueElementName(nameStructure, *defaultName);
  } else {
    newName = getUniqueElementName(nameStructure, StringHandler::toCamelCase(name));
  }
  return newName;
}

/*!
 * \brief GraphicsView::getUniqueElementName
 * Creates a unique element name.
 * \param nameStructure
 * \param elementName
 * \param number
 * \return
 */
QString GraphicsView::getUniqueElementName(const QString &nameStructure, QString elementName, int number)
{
  QString name = elementName;
  if (number > 0) {
    if (!name.isEmpty()) {
      bool ok;
      int endNumber = name.right(1).toInt(&ok);
      if (ok) {
        number = endNumber + 1;
        elementName.chop(1);
      }
    }
    name = QString("%1%2").arg(elementName).arg(number);
  }

  if (!checkElementName(nameStructure, name)) {
    name = getUniqueElementName(nameStructure, elementName, ++number);
  }
  return name;
}

/*!
 * \brief GraphicsView::checkElementName
 * Checks the element name against the Modelica keywords as well.
 * Checks if the element name is same as class name.
 * Checks if the element with the same name already exists or not.
 * \param nameStructure
 * \param elementName
 * \return
 */
bool GraphicsView::checkElementName(const QString &nameStructure, QString elementName)
{
  // if element name is any keyword of Modelica
  if (mpModelWidget->getLibraryTreeItem()->isModelica()) {
    if (ModelicaHighlighter::getKeywords().contains(elementName)) {
      return false;
    }
  }
  // if element name is same as class name
  QString className = nameStructure;
  if (mpModelWidget->getLibraryTreeItem()->isInPackageOneFile()) {
    className = StringHandler::getLastWordAfterDot(className);
  }
  if (className.compare(elementName) == 0) {
    return false;
  }
  // if element with same name exists
  foreach (Element *pElement, mElementsList) {
    if (pElement->getName().compare(elementName, Qt::CaseSensitive) == 0) {
      return false;
    }
  }
  return true;
}

/*!
 * \brief GraphicsView::createModelInstanceConnection
 * Creates a Connection and returns it.
 * \param pModelInstance
 * \param pConnectionLineAnnotation
 * \return
 */
ModelInstance::Connection *GraphicsView::createModelInstanceConnection(ModelInstance::Model *pModelInstance, LineAnnotation *pConnectionLineAnnotation)
{
  ModelInstance::Connection *pConnection = new ModelInstance::Connection(pModelInstance, pConnectionLineAnnotation->getStartElementName(),
                                                                         pConnectionLineAnnotation->getEndElementName(), pConnectionLineAnnotation->getShapeAnnotationJSON());
  pModelInstance->addConnection(pConnection);
  return pConnection;
}

/*!
 * \brief GraphicsView::addConnectionHelper
 * Helper function to add connection.
 * \param pConnectionLineAnnotation
 * \return
 */
bool GraphicsView::addConnectionHelper(LineAnnotation *pConnectionLineAnnotation)
{
  const QString startElementName = pConnectionLineAnnotation->getStartElementName();
  const QString endElementName = pConnectionLineAnnotation->getEndElementName();
  if (mpModelWidget->getModelInstance()->isValidConnection(startElementName, endElementName)) {
    ModelInfo oldModelInfo = mpModelWidget->createModelInfo();
    ModelInstance::Connection *pConnection = GraphicsView::createModelInstanceConnection(mpModelWidget->getModelInstance(), pConnectionLineAnnotation);
    if (pConnection && addConnectionToClass(pConnectionLineAnnotation)) {
      addConnectionToView(pConnectionLineAnnotation, false);
      ModelInfo newModelInfo = mpModelWidget->createModelInfo();
      mpModelWidget->getUndoStack()->push(new OMCUndoCommand(mpModelWidget->getLibraryTreeItem(), oldModelInfo, newModelInfo, "Add Connection", true));
      mpModelWidget->updateModelText();
      return true;
    } else {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, tr("Failed to add connection <b>connect(%1, %2)</b>.").arg(startElementName, endElementName),
                                                            Helper::scriptingKind, Helper::errorLevel));
      return false;
    }
  } else {
    QMessageBox::critical(MainWindow::instance(), QString("%1 - %2").arg(Helper::applicationName, Helper::error),
                          GUIMessages::getMessage(GUIMessages::MISMATCHED_CONNECTORS_IN_CONNECT).arg(startElementName, endElementName), QMessageBox::Ok);
    return false;
  }
}

/*!
 * \brief GraphicsView::connectionExists
 * Checks if the connection already exists.
 * \param startElementName
 * \param endElementName
 * \param inherited
 * \return
 */
bool GraphicsView::connectionExists(const QString &startElementName, const QString &endElementName, bool inherited)
{
  QList<LineAnnotation*> connections;
  if (!inherited) {
    connections = mConnectionsList;
  } else {
    connections = mInheritedConnectionsList;
  }
  foreach (LineAnnotation *pConnectionLineAnnotation, connections) {
    if (pConnectionLineAnnotation->getStartElementName().compare(startElementName) == 0 && pConnectionLineAnnotation->getEndElementName().compare(endElementName) == 0) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, tr("Connection connect(%1, %2) already exists.").arg(startElementName, endElementName),
                                                            Helper::scriptingKind, Helper::errorLevel));
      return true;
    }
  }
  return false;
}

/*!
 * \brief updateConnectionIndexes
 * Updates the connection indexes in the connection name with the passed index.
 * \param connectionComponentName
 * \param componentConnectionIndex
 * \return
 */
QString updateConnectionIndexes(const QString &connectionComponentName, int &componentConnectionIndex) {
  QString newConnectionComponentName = "";
  int endIndex = connectionComponentName.lastIndexOf(']');
  int startIndex = connectionComponentName.lastIndexOf('[', endIndex);
  if (startIndex > -1 && endIndex > -1) {
    newConnectionComponentName = connectionComponentName.left(startIndex);
    newConnectionComponentName += "[";
    QStringList range = connectionComponentName.mid(startIndex + 1, endIndex - startIndex - 1).split(':');
    if (range.size() > 1) {
      newConnectionComponentName += QString("%1:%2").arg(componentConnectionIndex).arg(componentConnectionIndex + (range.at(1).toInt() - range.at(0).toInt()));
      componentConnectionIndex = componentConnectionIndex + (range.at(1).toInt() - range.at(0).toInt());
    } else {
      newConnectionComponentName += QString("%1").arg(componentConnectionIndex);
    }
    newConnectionComponentName += "]";
  }
  return newConnectionComponentName;
}

/*!
 * \brief GraphicsView::addConnectionDetails
 * Adds connection details by linking with start and end connector.
 * \param pConnectionLineAnnotation
 */
void GraphicsView::addConnectionDetails(LineAnnotation *pConnectionLineAnnotation)
{
  // Add the start element connection details.
  Element *pStartElement = pConnectionLineAnnotation->getStartElement();
  if (pStartElement) {
    if (pStartElement->getRootParentElement()) {
      pStartElement->getRootParentElement()->addConnectionDetails(pConnectionLineAnnotation);
      if (pConnectionLineAnnotation->isTransition()) {
        pStartElement->getRootParentElement()->setHasTransition(true);
      } else if (pConnectionLineAnnotation->isInitialState()) {
        pStartElement->getRootParentElement()->setIsInitialState(true);
      }
    } else {
      pStartElement->addConnectionDetails(pConnectionLineAnnotation);
      if (pConnectionLineAnnotation->isTransition()) {
        pStartElement->setHasTransition(true);
      } else if (pConnectionLineAnnotation->isInitialState()) {
        pStartElement->setIsInitialState(false);
      }
    }
  }
  // Add the end element connection details.
  Element *pEndElement = pConnectionLineAnnotation->getEndElement();
  if (pEndElement) {
    if (pEndElement->getRootParentElement()) {
      pEndElement->getRootParentElement()->addConnectionDetails(pConnectionLineAnnotation);
      if (pConnectionLineAnnotation->isTransition()) {
        pEndElement->getRootParentElement()->setHasTransition(true);
      }
    } else {
      pEndElement->addConnectionDetails(pConnectionLineAnnotation);
      if (pConnectionLineAnnotation->isTransition()) {
        pEndElement->setHasTransition(true);
      }
    }
  }
  pConnectionLineAnnotation->updateToolTip();
}

/*!
 * \brief GraphicsView::addConnectionToView
 * Adds the connection to the view.
 * \param pConnectionLineAnnotation
 * \param inherited
 */
void GraphicsView::addConnectionToView(LineAnnotation *pConnectionLineAnnotation, bool inherited)
{
  // first remove any corner items if they exist just to avoid double drawing
  pConnectionLineAnnotation->removeCornerItems();
  pConnectionLineAnnotation->drawCornerItems();
  pConnectionLineAnnotation->setCornerItemsActiveOrPassive();
  addConnectionDetails(pConnectionLineAnnotation);
  if (inherited) {
    addInheritedConnectionToList(pConnectionLineAnnotation);
  } else {
    addConnectionToList(pConnectionLineAnnotation);
  }
  addItem(pConnectionLineAnnotation);
  deleteConnectionFromOutOfSceneList(pConnectionLineAnnotation);
}

/*!
 * \brief GraphicsView::addConnectionToClass
 * Adds the connection to class.
 * \param pConnectionLineAnnotation - the connection to add.
 * \param deleteUndo - True when undo of a delete connection is called.
 * \return
 */
bool GraphicsView::addConnectionToClass(LineAnnotation *pConnectionLineAnnotation, bool deleteUndo)
{
  if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
    // if TLM connection
    bool connectionSuccessful = false;
    connectionSuccessful = OMSProxy::instance()->addConnection(pConnectionLineAnnotation->getStartElement()->getLibraryTreeItem()->getNameStructure(),
                                                                 pConnectionLineAnnotation->getEndElement()->getLibraryTreeItem()->getNameStructure());
    if (connectionSuccessful) {
      pConnectionLineAnnotation->updateOMSConnection();
      return true;
    } else {
      return false;
    }
  } else {
    MainWindow *pMainWindow = MainWindow::instance();
    Element *pStartElement = pConnectionLineAnnotation->getStartElement();
    Element *pEndElement = pConnectionLineAnnotation->getEndElement();
    if (deleteUndo) {
      if (pStartElement && pStartElement->isConnectorSizing()) {
        int connectionIndex = numberOfElementConnections(pConnectionLineAnnotation->getStartElement(), pConnectionLineAnnotation) + 1;
        QString newStartComponentName = updateConnectionIndexes(pConnectionLineAnnotation->getStartElementName(), connectionIndex);
        if (!newStartComponentName.isEmpty()) {
          pConnectionLineAnnotation->setStartElementName(newStartComponentName);
          pConnectionLineAnnotation->updateToolTip();
        }
      }
      if (pEndElement && pEndElement->isConnectorSizing()) {
        int connectionIndex = numberOfElementConnections(pConnectionLineAnnotation->getEndElement(), pConnectionLineAnnotation) + 1;
        QString newEndComponentName = updateConnectionIndexes(pConnectionLineAnnotation->getEndElementName(), connectionIndex);
        if (!newEndComponentName.isEmpty()) {
          pConnectionLineAnnotation->setEndElementName(newEndComponentName);
          pConnectionLineAnnotation->updateToolTip();
        }
      }
    }
    // add connection. show error if add connection fails. See #15288
    if (!pMainWindow->getOMCProxy()->addConnection(pConnectionLineAnnotation->getStartElementName(), pConnectionLineAnnotation->getEndElementName(),
                                                   mpModelWidget->getLibraryTreeItem()->getNameStructure(),
                                                   QString("annotate=").append(pConnectionLineAnnotation->getShapeAnnotation()))) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, GUIMessages::getMessage(
                                                              GUIMessages::ERROR_OCCURRED).arg(MainWindow::instance()->getOMCProxy()->getResult()).append("<br />").
                                                            append(GUIMessages::getMessage(GUIMessages::NO_OPENMODELICA_KEYWORDS)),
                                                            Helper::scriptingKind, Helper::errorLevel));
      return false;
    }
    // update connectorSizing only after omc accepts the connection
    GraphicsView::updateElementConnectorSizingParameter(this, mpModelWidget->getLibraryTreeItem()->getNameStructure(), pStartElement, pConnectionLineAnnotation);
    GraphicsView::updateElementConnectorSizingParameter(this, mpModelWidget->getLibraryTreeItem()->getNameStructure(), pEndElement, pConnectionLineAnnotation);
  }
  return true;
}

/*!
 * \brief elementIndexesRangeInConnection
 * Returns the element array index in connection.
 * It could be just index or range e.g., 1:3
 * \param connectionElementName
 * \return
 */
QStringList elementIndexesRangeInConnection(const QString &connectionElementName)
{
  int endIndex = connectionElementName.lastIndexOf(']');
  int startIndex = connectionElementName.lastIndexOf('[', endIndex);
  if (startIndex > -1 && endIndex > -1) {
    return connectionElementName.mid(startIndex + 1, endIndex - startIndex - 1).split(':');
  }
  return QStringList();
}

/*!
 * \brief elementIndexInConnection
 * Return the element array index used in connection.
 * If the index is range then the start of range is returned e.g., 1:3 returns 1 and 2:4 returns 2.
 * \param connectionElementName
 * \return
 */
int elementIndexInConnection(const QString &connectionElementName)
{
  QStringList range = elementIndexesRangeInConnection(connectionElementName);
  return range.value(0, "0").toInt();
}

/*!
 * \brief GraphicsView::deleteConnectionFromClass
 * Deletes the connection from class.
 * \param pConnectionLineAnnotation - the connection to delete.
 */
void GraphicsView::deleteConnectionFromClass(LineAnnotation *pConnectionLineAnnotation)
{
  // unselect the connection so it will not receive further signals
  pConnectionLineAnnotation->setSelected(false);
  pConnectionLineAnnotation->clearCollidingConnections();
  // Issue #12388. Call deleteConnectionFromList() here to makesure connectorSizing is handled properly.
  deleteConnectionFromList(pConnectionLineAnnotation);

  MainWindow *pMainWindow = MainWindow::instance();
  if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
    OMSProxy::instance()->deleteConnection(pConnectionLineAnnotation->getStartElementName(), pConnectionLineAnnotation->getEndElementName());
  } else {
    // delete the connection
    if (pMainWindow->getOMCProxy()->deleteConnection(pConnectionLineAnnotation->getStartElementName(), pConnectionLineAnnotation->getEndElementName(), mpModelWidget->getLibraryTreeItem()->getNameStructure())) {
      // update connectorSizing on start element if exists
      bool isStartComponentConnectorSizing = GraphicsView::updateElementConnectorSizingParameter(this, mpModelWidget->getLibraryTreeItem()->getNameStructure(), pConnectionLineAnnotation->getStartElement());
      // update connectorSizing on end element if exists
      bool isEndComponentConnectorSizing = GraphicsView::updateElementConnectorSizingParameter(this, mpModelWidget->getLibraryTreeItem()->getNameStructure(), pConnectionLineAnnotation->getEndElement());
      // if the element is connectorSizing then get the index used in deleted connection
      int startConnectionIndex = 0;
      if (isStartComponentConnectorSizing) {
        startConnectionIndex = elementIndexInConnection(pConnectionLineAnnotation->getStartElementName());
      }
      int endConnectionIndex = 0;
      if (isEndComponentConnectorSizing) {
        endConnectionIndex = elementIndexInConnection(pConnectionLineAnnotation->getEndElementName());
      }
      if (isStartComponentConnectorSizing || isEndComponentConnectorSizing) {
        // update the connections if some middle connectorSizing connection is removed
        foreach (LineAnnotation *pOtherConnectionLineAnnotation, mConnectionsList) {
          // if deleted connection then continue
          if (pOtherConnectionLineAnnotation == pConnectionLineAnnotation) {
            continue;
          }
          bool updateConnection = false;
          // start component matches
          QString startComponentName = pOtherConnectionLineAnnotation->getStartElementName();
          if (pOtherConnectionLineAnnotation->getStartElement() == pConnectionLineAnnotation->getStartElement()) {
            if (elementIndexInConnection(startComponentName) > startConnectionIndex) {
              pOtherConnectionLineAnnotation->setStartElementName(updateConnectionIndexes(startComponentName, startConnectionIndex));
              startConnectionIndex++;
              updateConnection = true;
            }
          }
          if (pOtherConnectionLineAnnotation->getStartElement() == pConnectionLineAnnotation->getEndElement()) {
            if (elementIndexInConnection(startComponentName) > endConnectionIndex) {
              pOtherConnectionLineAnnotation->setStartElementName(updateConnectionIndexes(startComponentName, endConnectionIndex));
              endConnectionIndex++;
              updateConnection = true;
            }
          }
          // end component matches
          QString endComponentName = pOtherConnectionLineAnnotation->getEndElementName();
          if (pOtherConnectionLineAnnotation->getEndElement() == pConnectionLineAnnotation->getEndElement()) {
            if (elementIndexInConnection(endComponentName) > endConnectionIndex) {
              pOtherConnectionLineAnnotation->setEndElementName(updateConnectionIndexes(endComponentName, endConnectionIndex));
              endConnectionIndex++;
              updateConnection = true;
            }
          }
          if (pOtherConnectionLineAnnotation->getEndElement() == pConnectionLineAnnotation->getStartElement()) {
            if (elementIndexInConnection(endComponentName) > startConnectionIndex) {
              pOtherConnectionLineAnnotation->setEndElementName(updateConnectionIndexes(endComponentName, startConnectionIndex));
              startConnectionIndex++;
              updateConnection = true;
            }
          }
          // update the connection with updated connectorSizing indexes.
          if (updateConnection) {
            pMainWindow->getOMCProxy()->updateConnectionNames(mpModelWidget->getLibraryTreeItem()->getNameStructure(), startComponentName, endComponentName,
                                                              pOtherConnectionLineAnnotation->getStartElementName(), pOtherConnectionLineAnnotation->getEndElementName());
            pOtherConnectionLineAnnotation->updateToolTip();
          }
        }
      }
    }
  }
  // Call removeConnectionDetails() now to remove the connection and set the start and end connector element to nullptr.
  removeConnectionDetails(pConnectionLineAnnotation);
  addConnectionToOutOfSceneList(pConnectionLineAnnotation);
  removeItem(pConnectionLineAnnotation);
  // Since we don't call getModelInstance on deleting a connection so we need to update instance JSON manually by removing the connection from it.
  if (mpModelWidget->getModelInstance()) {
    mpModelWidget->getModelInstance()->removeConnection(pConnectionLineAnnotation->getStartElementName(), pConnectionLineAnnotation->getEndElementName());
  }
}

/*!
 * \brief GraphicsView::removeConnectionDetails
 * Removes connection details that are linked with start and end connector.
 * \param pConnectionLineAnnotation
 */
void GraphicsView::removeConnectionDetails(LineAnnotation *pConnectionLineAnnotation)
{
  // Remove the start element connection details.
  Element *pStartElement = pConnectionLineAnnotation->getStartElement();
  if (pStartElement) {
    if (pStartElement->getRootParentElement()) {
      pStartElement->getRootParentElement()->removeConnectionDetails(pConnectionLineAnnotation);
      if (pConnectionLineAnnotation->isTransition()) {
        pStartElement->getRootParentElement()->setHasTransition(false);
      } else if (pConnectionLineAnnotation->isInitialState()) {
        pStartElement->getRootParentElement()->setIsInitialState(false);
      }
    } else {
      pStartElement->removeConnectionDetails(pConnectionLineAnnotation);
      if (pConnectionLineAnnotation->isTransition()) {
        pStartElement->setHasTransition(false);
      } else if (pConnectionLineAnnotation->isInitialState()) {
        pStartElement->setIsInitialState(false);
      }
    }
  }
  pConnectionLineAnnotation->setStartElement(0);
  // Remove the end element connection details.
  Element *pEndElement = pConnectionLineAnnotation->getEndElement();
  if (pEndElement) {
    if (pEndElement->getRootParentElement()) {
      pEndElement->getRootParentElement()->removeConnectionDetails(pConnectionLineAnnotation);
      if (pConnectionLineAnnotation->isTransition()) {
        pEndElement->getRootParentElement()->setHasTransition(false);
      }
    } else {
      pEndElement->removeConnectionDetails(pConnectionLineAnnotation);
      if (pConnectionLineAnnotation->isTransition()) {
        pEndElement->setHasTransition(false);
      }
    }
  }
  pConnectionLineAnnotation->setEndElement(0);
}

/*!
 * \brief GraphicsView::numberOfElementConnections
 * Counts the number of connections of the element.
 * \param pElement
 * \param pExcludeConnectionLineAnnotation
 * \return
 */
int GraphicsView::numberOfElementConnections(Element *pElement, LineAnnotation *pExcludeConnectionLineAnnotation)
{
  int connections = 0;
  QList<LineAnnotation*> connectionsList = mInheritedConnectionsList;
  connectionsList.append(mConnectionsList);
  foreach (LineAnnotation *pConnectionLineAnnotation, connectionsList) {
    if (pExcludeConnectionLineAnnotation && pExcludeConnectionLineAnnotation == pConnectionLineAnnotation) {
      continue;
    }
    connections += numberOfElementConnectionsInConnection(pElement, pConnectionLineAnnotation);
  }
  return connections;
}

/*!
 * \brief GraphicsView::numberOfElementConnectionsInConnection
 * Counts the connections of the element in one connection, e.g., 3 for element[2:4].
 * \param pElement
 * \param pConnectionLineAnnotation
 * \return
 */
int GraphicsView::numberOfElementConnectionsInConnection(Element *pElement, LineAnnotation *pConnectionLineAnnotation)
{
  QString connectionElementName;
  if (pConnectionLineAnnotation->getStartElement() == pElement) {
    connectionElementName = pConnectionLineAnnotation->getStartElementName();
  } else if (pConnectionLineAnnotation->getEndElement() == pElement) {
    connectionElementName = pConnectionLineAnnotation->getEndElementName();
  } else {
    return 0;
  }
  // A connection counts as one, e.g., element or element[2]. A range counts each index in it, e.g., element[2:4] counts as three.
  int connections = 1;
  QStringList range = elementIndexesRangeInConnection(connectionElementName);
  if (range.size() > 1) {
    connections += range.at(1).toInt() - range.at(0).toInt();
  }
  return connections;
}

/*!  * \brief GraphicsView::getConnectorName
 * Returns the name of the connector element as a string.
 * \param pConnector
 */
QString GraphicsView::getConnectorName(Element *pConnector)
{
  QString name;
  if (!pConnector) return name;

  if (pConnector->getParentElement()) {
    name = QString("%1.%2").arg(pConnector->getRootParentElement()->getName()).arg(pConnector->getName());
  } else {
    name = pConnector->getName();
  }

  if (!mpModelWidget->getLibraryTreeItem()->isSSP() && pConnector->isConnectorSizing()) {
    name = QString("%1[%2]").arg(name).arg(numberOfElementConnections(pConnector) + 1);
  }

  return name;
}

/*!
 * \brief GraphicsView::createModelInstanceTransition
 * Creates a transition object and adds it to the model instance.
 * \param pModelInstance
 * \param pTransitionLineAnnotation
 * \return
 */
ModelInstance::Transition *GraphicsView::createModelInstanceTransition(ModelInstance::Model *pModelInstance, LineAnnotation *pTransitionLineAnnotation)
{
  ModelInstance::Transition *pTransition = new ModelInstance::Transition(pModelInstance, pTransitionLineAnnotation->getStartElementName(),
                                                                         pTransitionLineAnnotation->getEndElementName(), pTransitionLineAnnotation->getCondition(),
                                                                         pTransitionLineAnnotation->getImmediate(), pTransitionLineAnnotation->getReset(),
                                                                         pTransitionLineAnnotation->getSynchronize(), pTransitionLineAnnotation->getPriority(),
                                                                         pTransitionLineAnnotation->getShapeAnnotationJSON());
  pModelInstance->addTransition(pTransition);
  return pTransition;
}

/*!
 * \brief GraphicsView::addTransitionHelper
 * Helper function to add the transition.
 * \param pTransitionLineAnnotation
 * \return
 */
bool GraphicsView::addTransitionHelper(LineAnnotation *pTransitionLineAnnotation)
{
  const QString startElementName = pTransitionLineAnnotation->getStartElementName();
  const QString endElementName = pTransitionLineAnnotation->getEndElementName();
  ModelInfo oldModelInfo = mpModelWidget->createModelInfo();
  ModelInstance::Transition *pTransition = GraphicsView::createModelInstanceTransition(mpModelWidget->getModelInstance(), pTransitionLineAnnotation);
  if (pTransition) {
    addTransitionToView(pTransitionLineAnnotation, false);
    addTransitionToClass(pTransitionLineAnnotation);
    ModelInfo newModelInfo = mpModelWidget->createModelInfo();
    mpModelWidget->getUndoStack()->push(new OMCUndoCommand(mpModelWidget->getLibraryTreeItem(), oldModelInfo, newModelInfo, "Add Transition", true));
    mpModelWidget->updateModelText();
    return true;
  } else {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, tr("Failed to add transition <b>transition(%1, %2)</b>.").arg(startElementName, endElementName),
                                                          Helper::scriptingKind, Helper::errorLevel));
    return false;
  }
}

/*!
 * \brief GraphicsView::updateTransition
 * Updates the transition.
 * \param pTransitionLineAnnotation
 * \return
 */
bool GraphicsView::updateTransition(LineAnnotation *pTransitionLineAnnotation)
{
  const QString startElementName = pTransitionLineAnnotation->getStartElementName();
  const QString endElementName = pTransitionLineAnnotation->getEndElementName();
  ModelInfo oldModelInfo = mpModelWidget->createModelInfo();
  QVector<ModelInstance::Transition*> transitions = mpModelWidget->getModelInstance()->getTransitions();
  for (int i = 0; i < transitions.size(); ++i) {
    auto pTransition = transitions.at(i);
    if (pTransition->getStartConnector()->getName().compare(startElementName) == 0 && pTransition->getEndConnector()->getName().compare(endElementName) == 0) {
      pTransition->setCondition(pTransitionLineAnnotation->getCondition());
      pTransition->setImmediate(pTransitionLineAnnotation->getImmediate());
      pTransition->setReset(pTransitionLineAnnotation->getReset());
      pTransition->setSynchronize(pTransitionLineAnnotation->getSynchronize());
      pTransition->setPriority(pTransitionLineAnnotation->getPriority());
      ModelInfo newModelInfo = mpModelWidget->createModelInfo();
      mpModelWidget->getUndoStack()->push(new OMCUndoCommand(mpModelWidget->getLibraryTreeItem(), oldModelInfo, newModelInfo, "Add Transition", true));
      mpModelWidget->updateModelText();
      return true;
    }
  }

  MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, tr("Failed to update transition <b>transition(%1, %2)</b>.").arg(startElementName, endElementName),
                                                        Helper::scriptingKind, Helper::errorLevel));
  return false;
}

/*!
 * \brief GraphicsView::addTransitionToView
 * Adds the transition to the view.
 * \param pTransitionLineAnnotation
 * \param inherited
 */
void GraphicsView::addTransitionToView(LineAnnotation *pTransitionLineAnnotation, bool inherited)
{
  // first remove any corner items if they exist just to avoid double drawing
  pTransitionLineAnnotation->removeCornerItems();
  pTransitionLineAnnotation->drawCornerItems();
  pTransitionLineAnnotation->setCornerItemsActiveOrPassive();
  addConnectionDetails(pTransitionLineAnnotation);
  if (inherited) {
    addInheritedTransitionToList(pTransitionLineAnnotation);
  } else {
    addTransitionToList(pTransitionLineAnnotation);
  }

  if (pTransitionLineAnnotation->getTextAnnotation()) {
    pTransitionLineAnnotation->getTextAnnotation()->setTextString("%condition");
    pTransitionLineAnnotation->getTextAnnotation()->updateTextString();
    pTransitionLineAnnotation->updateTransitionTextPosition();
  }

  addItem(pTransitionLineAnnotation);
}

/*!
 * \brief GraphicsView::addTransitionToClass
 * Adds the transition to class.
 * \param pTransitionLineAnnotation - the transition to add.
 */
void GraphicsView::addTransitionToClass(LineAnnotation *pTransitionLineAnnotation)
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  if (pOMCProxy->addTransition(mpModelWidget->getLibraryTreeItem()->getNameStructure(), pTransitionLineAnnotation->getStartElementName(),
                               pTransitionLineAnnotation->getEndElementName(), pTransitionLineAnnotation->getCondition(),
                               pTransitionLineAnnotation->getImmediate(), pTransitionLineAnnotation->getReset(),
                               pTransitionLineAnnotation->getSynchronize(), pTransitionLineAnnotation->getPriority(),
                               QString("annotate=$annotation(%1,%2)").arg(pTransitionLineAnnotation->getShapeAnnotation())
                               .arg(pTransitionLineAnnotation->getTextAnnotation()->getShapeAnnotation()))) {
  }
}

/*!
 * \brief GraphicsView::removeTransitionFromView
 * Removes the transition from the view.
 * \param pTransitionLineAnnotation
 */
void GraphicsView::removeTransitionFromView(LineAnnotation *pTransitionLineAnnotation)
{
  removeConnectionDetails(pTransitionLineAnnotation);
  deleteTransitionFromList(pTransitionLineAnnotation);
  addTransitionToOutOfSceneList(pTransitionLineAnnotation);
  if (pTransitionLineAnnotation->getTextAnnotation()) {
    pTransitionLineAnnotation->getTextAnnotation()->setTextString("%condition");
    pTransitionLineAnnotation->getTextAnnotation()->updateTextString();
    pTransitionLineAnnotation->updateTransitionTextPosition();
  }
  removeItem(pTransitionLineAnnotation);
}

/*!
 * \brief GraphicsView::deleteTransitionFromClass
 * Deletes the transition from class.
 * \param pTransitionLineAnnotation - the transition to delete.
 */
void GraphicsView::deleteTransitionFromClass(LineAnnotation *pTransitionLineAnnotation)
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  pOMCProxy->deleteTransition(mpModelWidget->getLibraryTreeItem()->getNameStructure(), pTransitionLineAnnotation->getStartElementName(),
                              pTransitionLineAnnotation->getEndElementName(), pTransitionLineAnnotation->getCondition(),
                              pTransitionLineAnnotation->getImmediate(), pTransitionLineAnnotation->getReset(),
                              pTransitionLineAnnotation->getSynchronize(), pTransitionLineAnnotation->getPriority());

  // Since we don't call getModelInstance on deleting a transition so we need to update instance JSON manually by removing the transition from it.
  if (mpModelWidget->getModelInstance()) {
    mpModelWidget->getModelInstance()->removeTransition(pTransitionLineAnnotation->getStartElementName(), pTransitionLineAnnotation->getEndElementName());
  }
}

/*!
 * \brief GraphicsView::removeTransitionsFromView
 * Removes the transitions from the view.
 */
void GraphicsView::removeTransitionsFromView()
{
  foreach (LineAnnotation *pTransitionLineAnnotation, mTransitionsList) {
    deleteTransitionFromList(pTransitionLineAnnotation);
    removeItem(pTransitionLineAnnotation);
  }
}

/*!
 * \brief GraphicsView::createModelInstanceInitialState
 * Creates the InitialState object and adds it to the model instance.
 * \param pModelInstance
 * \param pInitialStateLineAnnotation
 * \return
 */
ModelInstance::InitialState *GraphicsView::createModelInstanceInitialState(ModelInstance::Model *pModelInstance, LineAnnotation *pInitialStateLineAnnotation)
{
  ModelInstance::InitialState *pInitialState = new ModelInstance::InitialState(pModelInstance, pInitialStateLineAnnotation->getStartElementName(),
                                                                               pInitialStateLineAnnotation->getShapeAnnotationJSON());
  pModelInstance->addInitialState(pInitialState);
  return pInitialState;
}

/*!
 * \brief GraphicsView::addInitialStateToView
 * Adds the initial state to the view.
 * \param pInitialStateLineAnnotation
 * \param inherited
 */
void GraphicsView::addInitialStateToView(LineAnnotation *pInitialStateLineAnnotation, bool inherited)
{
  // first remove any corner items if they exist just to avoid double drawing
  pInitialStateLineAnnotation->removeCornerItems();
  pInitialStateLineAnnotation->drawCornerItems();
  pInitialStateLineAnnotation->setCornerItemsActiveOrPassive();
  addConnectionDetails(pInitialStateLineAnnotation);
  if (inherited) {
    addInheritedInitialStateToList(pInitialStateLineAnnotation);
  } else {
    addInitialStateToList(pInitialStateLineAnnotation);
  }

  addItem(pInitialStateLineAnnotation);
}

/*!
 * \brief GraphicsView::addInitialStateToClass
 * Adds the initial state to class.
 * \param pInitialStateLineAnnotation - the initial state to add.
 */
void GraphicsView::addInitialStateToClass(LineAnnotation *pInitialStateLineAnnotation)
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  if (pOMCProxy->addInitialState(mpModelWidget->getLibraryTreeItem()->getNameStructure(),
                                 pInitialStateLineAnnotation->getStartElementName(),
                                 QString("annotate=").append(pInitialStateLineAnnotation->getShapeAnnotation()))) {
  }
}

/*!
 * \brief GraphicsView::removeInitialStateFromView
 * Removes the initial state from the view.
 * \param pInitialStateLineAnnotation
 */
void GraphicsView::removeInitialStateFromView(LineAnnotation *pInitialStateLineAnnotation)
{
  removeConnectionDetails(pInitialStateLineAnnotation);
  deleteInitialStateFromList(pInitialStateLineAnnotation);
  addInitialStateToOutOfSceneList(pInitialStateLineAnnotation);
  removeItem(pInitialStateLineAnnotation);
}

/*!
 * \brief GraphicsView::deleteInitialStateFromClass
 * Deletes the initial state from class.
 * \param pInitialStateLineAnnotation - the initial state to delete.
 */
void GraphicsView::deleteInitialStateFromClass(LineAnnotation *pInitialStateLineAnnotation)
{
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  pOMCProxy->deleteInitialState(mpModelWidget->getLibraryTreeItem()->getNameStructure(), pInitialStateLineAnnotation->getStartElementName());
  // Since we don't call getModelInstance on deleting a initial state so we need to update instance JSON manually by removing the initial state from it.
  if (mpModelWidget->getModelInstance()) {
    mpModelWidget->getModelInstance()->removeInitialState(pInitialStateLineAnnotation->getStartElementName());
  }
}

/*!
 * \brief GraphicsView::removeInitialStatesFromView
 * Removes the initial states from the view.
 */
void GraphicsView::removeInitialStatesFromView()
{
  foreach (LineAnnotation *pInitialStateLineAnnotation, mInitialStatesList) {
    deleteInitialStateFromList(pInitialStateLineAnnotation);
    removeItem(pInitialStateLineAnnotation);
  }
}

/*!
 * \brief GraphicsView::addShapeToList
 * \param pShape
 * \param index
 */
void GraphicsView::addShapeToList(ShapeAnnotation *pShape, int index)
{
  if (index <= -1) {
    mShapesList.append(pShape);
  } else {
    mShapesList.insert(index, pShape);
  }
}

/*!
 * \brief GraphicsView::deleteShape
 * Deletes the shape from the icon/diagram layer.
 * \param pShapeAnnotation
 */
void GraphicsView::deleteShape(ShapeAnnotation *pShapeAnnotation)
{
  pShapeAnnotation->setSelected(false);
  mpModelWidget->getUndoStack()->push(new DeleteShapeCommand(pShapeAnnotation));
}

/*!
 * \brief GraphicsView::deleteShapeFromList
 * \param pShape
 * \return
 */
int GraphicsView::deleteShapeFromList(ShapeAnnotation *pShape)
{
  int index = mShapesList.indexOf(pShape);
  mShapesList.removeOne(pShape);
  return index;
}

/*!
 * \brief GraphicsView::reOrderShapes
 * Reorders the shapes.
 */
void GraphicsView::reOrderShapes()
{
  int zValue = 0;
  // set stacking order for inherited shapes
  foreach (ShapeAnnotation *pShapeAnnotation, mInheritedShapesList) {
    zValue++;
    pShapeAnnotation->setZValue(zValue);
  }
  // set stacking order for shapes.
  foreach (ShapeAnnotation *pShapeAnnotation, mShapesList) {
    zValue++;
    pShapeAnnotation->setZValue(zValue);
  }
}

/*!
 * \brief GraphicsView::setShapesOrder
 * Sets the order of the shapes. The last shape is on top.
 * \param shapes - the shapes of this view in the new order.
 */
void GraphicsView::setShapesOrder(const QList<ShapeAnnotation*> &shapes)
{
  mShapesList = shapes;
  reOrderShapes();
  setAddClassAnnotationNeeded(true);
}

/*!
 * \brief GraphicsView::changeShapesOrder
 * Pushes a command to the undo stack if the new order is different.
 * \param text - the name of the command.
 * \param shapes - the shapes of this view in the new order.
 */
void GraphicsView::changeShapesOrder(const QString &text, const QList<ShapeAnnotation*> &shapes)
{
  if (shapes == mShapesList) {
    return;
  }
  mpModelWidget->beginMacro(text);
  mpModelWidget->getUndoStack()->push(new ReorderShapesCommand(this, mShapesList, shapes));
  mpModelWidget->updateClassAnnotationIfNeeded();
  mpModelWidget->updateModelText();
  mpModelWidget->endMacro();
}

/*!
 * \brief GraphicsView::clearGraphicsView
 * Clears everything from the GraphicsView.
 */
void GraphicsView::clearGraphicsView()
{
  removeAllShapes();
  removeOutOfSceneShapes();
  removeAllConnections();
  removeOutOfSceneConnections();
  removeAllTransitions();
  removeOutOfSceneTransitions();
  removeAllInitialStates();
  removeOutOfSceneInitialStates();
  removeClassComponents();
  removeOutOfSceneClassComponents();
  removeInheritedClassShapes();
  removeInheritedClassConnections();
  removeInheritedClassTransitions();
  removeInheritedClassInitialStates();
  removeInheritedClassElements();
  removeErrorTextShape();
  scene()->clear();
  mAllItems.clear();
}

/*!
 * \brief GraphicsView::clearGraphicsViewsExceptOutOfSceneItems
 * Clears everything from the GraphicsView except for out of scene items.
 */
void GraphicsView::clearGraphicsViewsExceptOutOfSceneItems()
{
  removeAllShapes();
  removeAllConnections();
  removeAllTransitions();
  removeAllInitialStates();
  removeClassComponents();
  removeInheritedClassShapes();
  removeInheritedClassConnections();
  removeInheritedClassTransitions();
  removeInheritedClassInitialStates();
  removeInheritedClassElements();
  removeErrorTextShape();
  scene()->clear();
  mAllItems.clear();
}

/*!
 * \brief GraphicsView::removeClassComponents
 * Removes all the class components.
 */
void GraphicsView::removeClassComponents()
{
  foreach (Element *pElement, mElementsList) {
    pElement->removeChildren();
    deleteElementFromList(pElement);
    removeElementItem(pElement);
    delete pElement->getOriginItem();
    delete pElement->getBottomLeftResizerItem();
    delete pElement->getTopLeftResizerItem();
    delete pElement->getTopRightResizerItem();
    delete pElement->getBottomRightResizerItem();
    delete pElement;
  }
}

/*!
 * \brief GraphicsView::removeShapesFromScene
 * Removes the shapes from the scene.
 */
void GraphicsView::removeShapesFromScene()
{
  foreach (ShapeAnnotation *pShapeAnnotation, mShapesList) {
    removeItem(pShapeAnnotation);
    removeItem(pShapeAnnotation->getOriginItem());
    deleteShapeFromList(pShapeAnnotation);
  }
}

/*!
 * \brief GraphicsView::removeElementsFromView
 * Removes all the elements from the scene and add them to mOutOfSceneElementsList.
 */
void GraphicsView::removeElementsFromScene()
{
  foreach (Element *pElement, mElementsList) {
    removeElementItem(pElement);
    addElementToOutOfSceneList(pElement);
    deleteElementFromList(pElement);
  }
}

/*!
 * \brief GraphicsView::removeOutOfSceneClassComponents
 * Removes all the class components that are not deleted but are removed from scene.
 */
void GraphicsView::removeOutOfSceneClassComponents()
{
  foreach (Element *pComponent, mOutOfSceneElementsList) {
    pComponent->removeChildren();
    deleteElementFromOutOfSceneList(pComponent);
    delete pComponent->getOriginItem();
    delete pComponent->getBottomLeftResizerItem();
    delete pComponent->getTopLeftResizerItem();
    delete pComponent->getTopRightResizerItem();
    delete pComponent->getBottomRightResizerItem();
    delete pComponent;
  }
}

/*!
 * \brief GraphicsView::removeInheritedClassShapes
 * Removes all the inherited class shapes.
 */
void GraphicsView::removeInheritedClassShapes()
{
  foreach (ShapeAnnotation *pShapeAnnotation, mInheritedShapesList) {
    deleteInheritedShapeFromList(pShapeAnnotation);
    removeItem(pShapeAnnotation);
    removeItem(pShapeAnnotation->getOriginItem());
    delete pShapeAnnotation;
  }
}

/*!
 * \brief GraphicsView::removeInheritedClassElements
 * Removes all the class inherited elements.
 */
void GraphicsView::removeInheritedClassElements()
{
  foreach (Element *pElement, mInheritedElementsList) {
    pElement->removeChildren();
    deleteInheritedElementFromList(pElement);
    removeElementItem(pElement);
    delete pElement->getOriginItem();
    delete pElement->getBottomLeftResizerItem();
    delete pElement->getTopLeftResizerItem();
    delete pElement->getTopRightResizerItem();
    delete pElement->getBottomRightResizerItem();
    delete pElement;
  }
}

/*!
 * \brief GraphicsView::removeInheritedClassConnections
 * Removes all the class inherited connections.
 */
void GraphicsView::removeInheritedClassConnections()
{
  foreach (LineAnnotation *pConnectionLineAnnotation, mInheritedConnectionsList) {
    pConnectionLineAnnotation->clearCollidingConnections();
    deleteInheritedConnectionFromList(pConnectionLineAnnotation);
    removeItem(pConnectionLineAnnotation);
    delete pConnectionLineAnnotation;
  }
}

/*!
 * \brief GraphicsView::removeInheritedClassTransitions
 * Removes all the class inherited transitions.
 */
void GraphicsView::removeInheritedClassTransitions()
{
  foreach (LineAnnotation *pTransitionLineAnnotation, mInheritedTransitionsList) {
    removeConnectionDetails(pTransitionLineAnnotation);
    deleteInheritedTransitionFromList(pTransitionLineAnnotation);
    removeItem(pTransitionLineAnnotation);
    delete pTransitionLineAnnotation;
  }
}

/*!
 * \brief GraphicsView::removeInheritedClassInitialStates
 * Removes all the class inherited initial states.
 */
void GraphicsView::removeInheritedClassInitialStates()
{
  foreach (LineAnnotation *pInitialStateLineAnnotation, mInheritedInitialStatesList) {
    deleteInheritedInitialStateFromList(pInitialStateLineAnnotation);
    removeItem(pInitialStateLineAnnotation);
    delete pInitialStateLineAnnotation;
  }
}

/*!
 * \brief GraphicsView::removeOutOfSceneShapes
 * Removes all the shapes that are not deleted but are removed from scene.
 */
void GraphicsView::removeOutOfSceneShapes()
{
  foreach (ShapeAnnotation *pShapeAnnotation, mOutOfSceneShapesList) {
    deleteShapeFromOutOfSceneList(pShapeAnnotation);
    delete pShapeAnnotation;
  }
}

/*!
 * \brief GraphicsView::removeConnectionsFromScene
 * Removes all the connections from the scene and add them to mOutOfSceneConnectionsList.
 */
void GraphicsView::removeConnectionsFromScene()
{
  foreach (LineAnnotation *pConnectionLineAnnotation, mConnectionsList) {
    pConnectionLineAnnotation->clearCollidingConnections();
    removeConnectionDetails(pConnectionLineAnnotation);
    removeItem(pConnectionLineAnnotation);
    addConnectionToOutOfSceneList(pConnectionLineAnnotation);
    deleteConnectionFromList(pConnectionLineAnnotation);
  }
}

/*!
 * \brief GraphicsView::removeOutOfSceneConnections
 * Removes all the connections that are not deleted but are removed from scene.
 */
void GraphicsView::removeOutOfSceneConnections()
{
  foreach (LineAnnotation *pLineAnnotation, mOutOfSceneConnectionsList) {
    deleteConnectionFromOutOfSceneList(pLineAnnotation);
    delete pLineAnnotation;
  }
}

/*!
 * \brief GraphicsView::removeTransitionsFromScene
 * Removes all the transitons from the scene and add them to mOutOfSceneTransitionsList.
 */
void GraphicsView::removeTransitionsFromScene()
{
  foreach (LineAnnotation *pTransitionLineAnnotation, mTransitionsList) {
    removeConnectionDetails(pTransitionLineAnnotation);
    removeItem(pTransitionLineAnnotation);
    addTransitionToOutOfSceneList(pTransitionLineAnnotation);
    deleteTransitionFromList(pTransitionLineAnnotation);
  }
}

/*!
 * \brief GraphicsView::removeOutOfSceneTransitions
 * Removes all the class transitions that are not deleted but are removed from scene.
 */
void GraphicsView::removeOutOfSceneTransitions()
{
  foreach (LineAnnotation *pLineAnnotation, mOutOfSceneTransitionsList) {
    deleteTransitionFromOutOfSceneList(pLineAnnotation);
    delete pLineAnnotation;
  }
}

/*!
 * \brief GraphicsView::removeInitialStatesFromScene
 * Removes all the initial states from the scene and add them to mOutOfSceneInitialStatesList.
 */
void GraphicsView::removeInitialStatesFromScene()
{
  foreach (LineAnnotation *pInitialStateLineAnnotation, mInitialStatesList) {
    removeConnectionDetails(pInitialStateLineAnnotation);
    removeItem(pInitialStateLineAnnotation);
    addInitialStateToOutOfSceneList(pInitialStateLineAnnotation);
    deleteInitialStateFromList(pInitialStateLineAnnotation);
  }
}

/*!
 * \brief GraphicsView::removeOutOfSceneInitialStates
 * Removes all the initial states that are not deleted but are removed from scene.
 */
void GraphicsView::removeOutOfSceneInitialStates()
{
  foreach (LineAnnotation *pLineAnnotation, mOutOfSceneInitialStatesList) {
    deleteInitialStateFromOutOfSceneList(pLineAnnotation);
    delete pLineAnnotation;
  }
}

void GraphicsView::createLineShape(QPointF point)
{
  if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) {
    return;
  }

  if (!isCreatingLineShape()) {
    mpLineShapeAnnotation = new LineAnnotation("", this);
    mpModelWidget->getUndoStack()->push(new AddShapeCommand(mpLineShapeAnnotation));
    setIsCreatingLineShape(true);
    mpLineShapeAnnotation->addPoint(point);
    mpLineShapeAnnotation->addPoint(point);
  } else {  // if we are already creating a line then only add one point.
    mpLineShapeAnnotation->addPoint(point);
  }
}

void GraphicsView::createPolygonShape(QPointF point)
{
  if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) {
    return;
  }

  if (!isCreatingPolygonShape()) {
    mpPolygonShapeAnnotation = new PolygonAnnotation("", this);
    mpModelWidget->getUndoStack()->push(new AddShapeCommand(mpPolygonShapeAnnotation));
    setIsCreatingPolygonShape(true);
    mpPolygonShapeAnnotation->addPoint(point);
    mpPolygonShapeAnnotation->addPoint(point);
    mpPolygonShapeAnnotation->addPoint(point);
  } else { // if we are already creating a polygon then only add one point.
    mpPolygonShapeAnnotation->addPoint(point);
  }
}

void GraphicsView::createRectangleShape(QPointF point)
{
  if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) {
    return;
  }

  if (!isCreatingRectangleShape()) {
    mpRectangleShapeAnnotation = new RectangleAnnotation("", this);
    mpModelWidget->getUndoStack()->push(new AddShapeCommand(mpRectangleShapeAnnotation));
    setIsCreatingRectangleShape(true);
    mpRectangleShapeAnnotation->replaceExtent(0, point);
    mpRectangleShapeAnnotation->replaceExtent(1, point);
  } else { // if we are already creating a rectangle then finish creating it.
    finishDrawingRectangleShape();
  }
}

void GraphicsView::createEllipseShape(QPointF point)
{
  if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) {
    return;
  }

  if (!isCreatingEllipseShape()) {
    mpEllipseShapeAnnotation = new EllipseAnnotation("", this);
    mpModelWidget->getUndoStack()->push(new AddShapeCommand(mpEllipseShapeAnnotation));
    setIsCreatingEllipseShape(true);
    mpEllipseShapeAnnotation->replaceExtent(0, point);
    mpEllipseShapeAnnotation->replaceExtent(1, point);
  } else { // if we are already creating an ellipse then finish creating it.
    finishDrawingEllipseShape();
  }
}

void GraphicsView::createTextShape(QPointF point)
{
  if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) {
    return;
  }

  if (!isCreatingTextShape()) {
    mpTextShapeAnnotation = new TextAnnotation("", this);
    mpModelWidget->getUndoStack()->push(new AddShapeCommand(mpTextShapeAnnotation));
    setIsCreatingTextShape(true);
    mpTextShapeAnnotation->setTextString("text");
    mpTextShapeAnnotation->replaceExtent(0, point);
    mpTextShapeAnnotation->replaceExtent(1, point);
  } else { // if we are already creating a text then finish creating it.
    finishDrawingTextShape();
  }
}

void GraphicsView::createBitmapShape(QPointF point)
{
  if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) {
    return;
  }

  if (!isCreatingBitmapShape()) {
    mpBitmapShapeAnnotation = new BitmapAnnotation(mpModelWidget->getLibraryTreeItem()->getFileName(), "", this);
    mpModelWidget->getUndoStack()->push(new AddShapeCommand(mpBitmapShapeAnnotation));
    setIsCreatingBitmapShape(true);
    mpBitmapShapeAnnotation->replaceExtent(0, point);
    mpBitmapShapeAnnotation->replaceExtent(1, point);
  } else { // if we are already creating a bitmap then finish creating it.
    finishDrawingBitmapShape();
  }
}

/*!
 * \brief GraphicsView::finishDrawingGenericShape
 * This function is called when shape creation operation is cancelled.
 * So we want to unselect the shapes in this case except for Text and Bitmap
 * since they have their respective pop-up dialogs which doesn't lead to selection and focus issue.
 */
void GraphicsView::finishDrawingGenericShape()
{
  if (mIsCreatingLineShape){
    finishDrawingLineShape();
    mpLineShapeAnnotation->setSelected(false);
  } else if (mIsCreatingPolygonShape)  {
    finishDrawingPolygonShape();
    mpPolygonShapeAnnotation->setSelected(false);
  } else if (mIsCreatingRectangleShape) {
    finishDrawingRectangleShape();
    mpRectangleShapeAnnotation->setSelected(false);
  } else if (mIsCreatingEllipseShape) {
    finishDrawingEllipseShape();
    mpEllipseShapeAnnotation->setSelected(false);
  } else if (mIsCreatingTextShape) {
    finishDrawingTextShape();
  } else /*Otherwise we have a bitmap*/{
    finishDrawingBitmapShape();
  }
}

void GraphicsView::finishDrawingLineShape(bool removeLastAddedPoint)
{
  setIsCreatingLineShape(false);
  if (removeLastAddedPoint) {
    mpLineShapeAnnotation->removePoint(mpLineShapeAnnotation->getPoints().size() - 1);
  }
  setOriginAdjustAndInitialize(mpLineShapeAnnotation);
  mpLineShapeAnnotation->setSelected(true);
  uncheckAllShapeDrawingActions();
  checkEmitUpdateSelect(false, mpLineShapeAnnotation);
}

void GraphicsView::finishDrawingPolygonShape(bool removeLastAddedPoint)
{
  setIsCreatingPolygonShape(false);
  if (removeLastAddedPoint) {
    mpPolygonShapeAnnotation->removePoint(mpPolygonShapeAnnotation->getPoints().size() - 1);
  }
  setOriginAdjustAndInitialize(mpPolygonShapeAnnotation);
  mpPolygonShapeAnnotation->setSelected(true);
  uncheckAllShapeDrawingActions();
  checkEmitUpdateSelect(false, mpPolygonShapeAnnotation);
}

void GraphicsView::finishDrawingRectangleShape()
{
  setIsCreatingRectangleShape(false);
  setOriginAdjustAndInitialize(mpRectangleShapeAnnotation);
  mpRectangleShapeAnnotation->setSelected(true);
  uncheckAllShapeDrawingActions();
  checkEmitUpdateSelect(false, mpRectangleShapeAnnotation);
}

void GraphicsView::finishDrawingEllipseShape()
{
  setIsCreatingEllipseShape(false);
  setOriginAdjustAndInitialize(mpEllipseShapeAnnotation);
  mpEllipseShapeAnnotation->setSelected(true);
  uncheckAllShapeDrawingActions();
  checkEmitUpdateSelect(false, mpEllipseShapeAnnotation);
}

void GraphicsView::finishDrawingTextShape()
{
  setIsCreatingTextShape(false);
  setOriginAdjustAndInitialize(mpTextShapeAnnotation);
  uncheckAllShapeDrawingActions();
  checkEmitUpdateSelect(true, mpTextShapeAnnotation);
}

void GraphicsView::finishDrawingBitmapShape() {
  setIsCreatingBitmapShape(false);
  setOriginAdjustAndInitialize(mpBitmapShapeAnnotation);
  uncheckAllShapeDrawingActions();
  checkEmitUpdateSelect(true, mpBitmapShapeAnnotation);
}

void GraphicsView::checkEmitUpdateSelect(const bool showPropertiesAndSelect, ShapeAnnotation* shapeAnnotation)
{
  MainWindow *pMainWindow = MainWindow::instance();
  pMainWindow->getConnectModeAction()->setChecked(true);
  if (showPropertiesAndSelect) {
    shapeAnnotation->showShapeProperties();
    // set the focus back on GraphicsView once the shape properties dialog is closed.
    setFocus(Qt::ActiveWindowFocusReason);
  }
  mpModelWidget->updateClassAnnotationIfNeeded();
  mpModelWidget->updateModelText();
  if (showPropertiesAndSelect) {
    shapeAnnotation->setSelected(true);
  }
}

void GraphicsView::setOriginAdjustAndInitialize(ShapeAnnotation* shapeAnnotation)
{
  shapeAnnotation->setOrigin(shapeAnnotation->sceneBoundingRect().center());
  adjustInitializeDraw(shapeAnnotation);
}

void GraphicsView::setOriginAdjustAndInitialize(PolygonAnnotation* shapeAnnotation)
{
  shapeAnnotation->setOrigin(roundPoint(shapeAnnotation->sceneBoundingRect().center()));
  adjustInitializeDraw(shapeAnnotation);
}

void GraphicsView::adjustInitializeDraw(ShapeAnnotation* shapeAnnotation)
{
  if (dynamic_cast<LineAnnotation*>(shapeAnnotation) || dynamic_cast<PolygonAnnotation*>(shapeAnnotation)) {
    shapeAnnotation->adjustPointsWithOrigin();
  } else {
    shapeAnnotation->adjustExtentsWithOrigin();
  }
  shapeAnnotation->drawCornerItems();
  shapeAnnotation->applyTransformation();
}

/*!
 * \brief GraphicsView::itemsBoundingRect
 * Gets the bounding rectangle of all the items added to the view, excluding background and so on.
 * \param onlySelected - items bounding rect of only selected items.
 * \return
 */
QRectF GraphicsView::itemsBoundingRect(bool onlySelected)
{
  QRectF rect;
  foreach (Element *pElement, mElementsList) {
    if (!onlySelected || pElement->isSelected()) {
      rect |= pElement->itemsBoundingRect();
    }
  }
  foreach (QGraphicsItem *item, mShapesList) {
    if (!onlySelected || item->isSelected()) {
      rect |= item->sceneBoundingRect();
    }
  }
  foreach (QGraphicsItem *item, mConnectionsList) {
    if (!onlySelected || item->isSelected()) {
      rect |= item->sceneBoundingRect();
    }
  }
  foreach (QGraphicsItem *item, mTransitionsList) {
    if (!onlySelected || item->isSelected()) {
      rect |= item->sceneBoundingRect();
    }
  }
  foreach (QGraphicsItem *item, mInitialStatesList) {
    if (!onlySelected || item->isSelected()) {
      rect |= item->sceneBoundingRect();
    }
  }
  foreach (Element *pElement, mInheritedElementsList) {
    if (!onlySelected || pElement->isSelected()) {
      rect |= pElement->itemsBoundingRect();
    }
  }
  foreach (QGraphicsItem *item, mInheritedShapesList) {
    if (!onlySelected || item->isSelected()) {
      rect |= item->sceneBoundingRect();
    }
  }
  foreach (QGraphicsItem *item, mInheritedConnectionsList) {
    if (!onlySelected || item->isSelected()) {
      rect |= item->sceneBoundingRect();
    }
  }
  foreach (QGraphicsItem *item, mInheritedTransitionsList) {
    if (!onlySelected || item->isSelected()) {
      rect |= item->sceneBoundingRect();
    }
  }
  foreach (QGraphicsItem *item, mInheritedInitialStatesList) {
    if (!onlySelected || item->isSelected()) {
      rect |= item->sceneBoundingRect();
    }
  }
  if (!onlySelected) {
    qreal x1, y1, x2, y2;
    rect.getCoords(&x1, &y1, &x2, &y2);
    rect.setCoords(x1 -5, y1 -5, x2 + 5, y2 + 5);
  }
  return mapFromScene(rect).boundingRect();
}

QPointF GraphicsView::snapPointToGrid(QPointF point)
{
  qreal stepX = mMergedCoordinateSystem.getHorizontalGridStep();
  qreal stepY = mMergedCoordinateSystem.getVerticalGridStep();
  point.setX(stepX * qFloor((point.x() / stepX) + 0.5));
  point.setY(stepY * qFloor((point.y() / stepY) + 0.5));
  return point;
}

QPointF GraphicsView::movePointByGrid(QPointF point, QPointF origin, bool useShiftModifier)
{
  qreal stepX = mMergedCoordinateSystem.getHorizontalGridStep() * ((useShiftModifier && QApplication::keyboardModifiers().testFlag(Qt::ShiftModifier)) ? 5 : 1);
  qreal stepY = mMergedCoordinateSystem.getVerticalGridStep() * ((useShiftModifier && QApplication::keyboardModifiers().testFlag(Qt::ShiftModifier)) ? 5 : 1);
  if (useShiftModifier && QApplication::keyboardModifiers().testFlag(Qt::ShiftModifier)) {
    int modX = (int)qFabs(origin.x()) % (int)stepX;
    int modY = (int)qFabs(origin.y()) % (int)stepY;
    if (modX != 0) {
      if ((point.x() < 0 && origin.x() > 0) || (point.x() > 0 && origin.x() < 0)) {
        stepX = modX;
      } else if ((point.x() > 0 && origin.x() > 0) || (point.x() < 0 && origin.x() < 0)) {
        stepX = stepX - modX;
      }
    }
    if (modY != 0) {
      if ((point.y() < 0 && origin.y() > 0) || (point.y() > 0 && origin.y() < 0)) {
        stepY = modY;
      } else if ((point.y() > 0 && origin.y() > 0) || (point.y() < 0 && origin.y() < 0)) {
        stepY = stepY - modY;
      }
    }
  }
  point.setX(qRound(point.x() / stepX) * stepX);
  point.setY(qRound(point.y() / stepY) * stepY);
  return point;
}

QPointF GraphicsView::roundPoint(QPointF point)
{
  qreal divisor = 0.5;
  qreal x = (fmod(point.x(), divisor) == 0) ? point.x() : qRound(point.x());
  qreal y = (fmod(point.y(), divisor) == 0) ? point.y() : qRound(point.y());
  return QPointF(x, y);
}

/*!
 * \brief GraphicsView::hasIconAnnotation
 * Checks if class has annotation.
 * \return
 */
bool GraphicsView::hasAnnotation()
{
  // check inherited shapes and components
  if (!mInheritedShapesList.isEmpty()) {
    return true;
  }
  foreach (Element *pInheritedElement, mInheritedElementsList) {
    if (pInheritedElement->hasShapeAnnotation() && pInheritedElement->isVisible()) {
      return true;
    }
  }
  // check shapes and components
  if (!mShapesList.isEmpty()) {
    return true;
  }
  foreach (Element *pElement, mElementsList) {
    if (pElement->hasShapeAnnotation() && pElement->isVisible()) {
      return true;
    }
  }
  return false;
}

/*!
 * \brief GraphicsView::addItem
 * Adds the QGraphicsItem from GraphicsView
 * \param pGraphicsItem
 */
void GraphicsView::addItem(QGraphicsItem *pGraphicsItem)
{
  if (!mAllItems.contains(pGraphicsItem)) {
    mAllItems.insert(pGraphicsItem);
    scene()->addItem(pGraphicsItem);
  }
}

/*!
 * \brief GraphicsView::removeItem
 * Removes the QGraphicsItem from GraphicsView
 * \param pGraphicsItem
 */
void GraphicsView::removeItem(QGraphicsItem *pGraphicsItem)
{
  if (mAllItems.contains(pGraphicsItem)) {
    mAllItems.remove(pGraphicsItem);
    scene()->removeItem(pGraphicsItem);
  }
}

/*!
 * \brief GraphicsView::fitInViewInternal
 * Fits the view.
 */
void GraphicsView::fitInViewInternal()
{
  // only resize the view if user has not set any custom scaling like zoom in and zoom out.
  if (!isCustomScale()) {
    // make the fitInView rectangle bigger so that the scene rectangle will show up properly on the screen.
    QRectF extentRectangle = mMergedCoordinateSystem.getExtentRectangle();
    qreal x1, y1, x2, y2;
    extentRectangle.getCoords(&x1, &y1, &x2, &y2);
    extentRectangle.setCoords(x1 -5, y1 -5, x2 + 5, y2 + 5);
    fitInView(extentRectangle, Qt::KeepAspectRatio);
  }
}

/*!
 * \brief GraphicsView::emitResetDynamicSelect
 * Emits the reset dynamic select signal.
 */
void GraphicsView::emitResetDynamicSelect()
{
  emit resetDynamicSelect();
}

/*!
 * \brief GraphicsView::createActions
 * Creates the actions for the GraphicsView.
 */
void GraphicsView::createActions()
{
  bool isSystemLibrary = mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView();
  // parameters Action
  mpParametersAction = new QAction(Helper::parameters, this);
  mpParametersAction->setStatusTip(tr("Shows the class parameters"));
  connect(mpParametersAction, &QAction::triggered, this, &GraphicsView::showParameters);
  // Graphics View Properties Action
  if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
    mpPropertiesAction = new QAction(Helper::systemSimulationInformation, this);
  } else {
    mpPropertiesAction = new QAction(Helper::properties, this);
  }
  connect(mpPropertiesAction, &QAction::triggered, this, &GraphicsView::showGraphicsViewProperties);
  // rename Action
  mpRenameAction = new QAction(Helper::rename, this);
  mpRenameAction->setStatusTip(Helper::renameTip);
  connect(mpRenameAction, &QAction::triggered, this, &GraphicsView::showRenameDialog);
  // Actions for shapes and Components
  // Manhattanize Action
  mpManhattanizeAction = new QAction(tr("Manhattanize"), this);
  mpManhattanizeAction->setStatusTip(tr("Manhattanize the lines"));
  mpManhattanizeAction->setDisabled(isSystemLibrary);
  connect(mpManhattanizeAction, &QAction::triggered, this, &GraphicsView::manhattanizeItems);
  // Delete Action
  mpDeleteAction = new QAction(ResourceCache::getIcon(":/Resources/icons/delete.svg"), Helper::deleteStr, this);
  mpDeleteAction->setStatusTip(tr("Deletes the item"));
  mpDeleteAction->setShortcut(QKeySequence::Delete);
  mpDeleteAction->setDisabled(isSystemLibrary);
  connect(mpDeleteAction, &QAction::triggered, this, &GraphicsView::deleteItems);
  // cut action
  mpCutAction = new QAction(ResourceCache::getIcon(":/Resources/icons/cut.svg"), tr("Cut"), this);
  mpCutAction->setShortcut(QKeySequence("Ctrl+x"));
  mpCutAction->setDisabled(isSystemLibrary);
  connect(mpCutAction, &QAction::triggered, this, &GraphicsView::cutItems);
  // copy action
  mpCopyAction = new QAction(ResourceCache::getIcon(":/Resources/icons/copy.svg"), Helper::copy, this);
  mpCopyAction->setShortcut(QKeySequence("Ctrl+c"));
  connect(mpCopyAction, &QAction::triggered, this, QOverload<>::of(&GraphicsView::copyItems));
  // paste action
  mpPasteAction = new QAction(ResourceCache::getIcon(":/Resources/icons/paste.svg"), tr("Paste"), this);
  mpPasteAction->setShortcut(QKeySequence("Ctrl+v"));
  mpPasteAction->setDisabled(isSystemLibrary);
  connect(mpPasteAction, &QAction::triggered, this, [this]() { pasteItems(); });
  // Duplicate Action
  mpDuplicateAction = new QAction(ResourceCache::getIcon(":/Resources/icons/duplicate.svg"), Helper::duplicate, this);
  mpDuplicateAction->setStatusTip(Helper::duplicateTip);
  mpDuplicateAction->setShortcut(QKeySequence("Ctrl+d"));
  mpDuplicateAction->setDisabled(isSystemLibrary);
  connect(mpDuplicateAction, &QAction::triggered, this, QOverload<>::of(&GraphicsView::duplicateItems));
  // Bring To Front Action
  mpBringToFrontAction = new QAction(ResourceCache::getIcon(":/Resources/icons/bring-to-front.svg"), tr("Bring to Front"), this);
  mpBringToFrontAction->setStatusTip(tr("Brings the item to front"));
  mpBringToFrontAction->setDisabled(isSystemLibrary);
  connect(mpBringToFrontAction, &QAction::triggered, this, &GraphicsView::bringToFront);
  // Bring Forward Action
  mpBringForwardAction = new QAction(ResourceCache::getIcon(":/Resources/icons/bring-forward.svg"), tr("Bring Forward"), this);
  mpBringForwardAction->setStatusTip(tr("Brings the item one level forward"));
  mpBringForwardAction->setDisabled(isSystemLibrary);
  connect(mpBringForwardAction, &QAction::triggered, this, &GraphicsView::bringForward);
  // Send To Back Action
  mpSendToBackAction = new QAction(ResourceCache::getIcon(":/Resources/icons/send-to-back.svg"), tr("Send to Back"), this);
  mpSendToBackAction->setStatusTip(tr("Sends the item to back"));
  mpSendToBackAction->setDisabled(isSystemLibrary);
  connect(mpSendToBackAction, &QAction::triggered, this, &GraphicsView::sendToBack);
  // Send Backward Action
  mpSendBackwardAction = new QAction(ResourceCache::getIcon(":/Resources/icons/send-backward.svg"), tr("Send Backward"), this);
  mpSendBackwardAction->setStatusTip(tr("Sends the item one level backward"));
  mpSendBackwardAction->setDisabled(isSystemLibrary);
  connect(mpSendBackwardAction, &QAction::triggered, this, &GraphicsView::sendBackward);
  // Rotate ClockWise Action
  mpRotateClockwiseAction = new QAction(ResourceCache::getIcon(":/Resources/icons/rotateclockwise.svg"), tr("Rotate Clockwise"), this);
  mpRotateClockwiseAction->setStatusTip(tr("Rotates the item clockwise"));
  mpRotateClockwiseAction->setShortcut(QKeySequence("Ctrl+r"));
  mpRotateClockwiseAction->setDisabled(isSystemLibrary);
  connect(mpRotateClockwiseAction, &QAction::triggered, this, &GraphicsView::rotateClockwise);
  // Rotate Anti-ClockWise Action
  mpRotateAntiClockwiseAction = new QAction(ResourceCache::getIcon(":/Resources/icons/rotateanticlockwise.svg"), tr("Rotate Anticlockwise"), this);
  mpRotateAntiClockwiseAction->setStatusTip(tr("Rotates the item anticlockwise"));
  mpRotateAntiClockwiseAction->setShortcut(QKeySequence("Ctrl+Shift+r"));
  mpRotateAntiClockwiseAction->setDisabled(isSystemLibrary);
  connect(mpRotateAntiClockwiseAction, &QAction::triggered, this, &GraphicsView::rotateAntiClockwise);
  // Flip Horizontal Action
  mpFlipHorizontalAction = new QAction(ResourceCache::getIcon(":/Resources/icons/flip-horizontal.svg"), tr("Flip Horizontal"), this);
  mpFlipHorizontalAction->setStatusTip(tr("Flips the item horizontally"));
  mpFlipHorizontalAction->setShortcut(QKeySequence("h"));
  mpFlipHorizontalAction->setDisabled(isSystemLibrary);
  connect(mpFlipHorizontalAction, &QAction::triggered, this, &GraphicsView::flipHorizontal);
  // Flip Vertical Action
  mpFlipVerticalAction = new QAction(ResourceCache::getIcon(":/Resources/icons/flip-vertical.svg"), tr("Flip Vertical"), this);
  mpFlipVerticalAction->setStatusTip(tr("Flips the item vertically"));
  mpFlipVerticalAction->setShortcut(QKeySequence("v"));
  mpFlipVerticalAction->setDisabled(isSystemLibrary);
  connect(mpFlipVerticalAction, &QAction::triggered, this, &GraphicsView::flipVertical);
  // create connector Action
  mpCreateConnectorAction = new QAction(tr("Create Connector"), this);
  mpCreateConnectorAction->setStatusTip(tr("Creates a connector"));
  connect(mpCreateConnectorAction, &QAction::triggered, this, &GraphicsView::createConnector);
  // cancel connection Action
  mpCancelConnectionAction = new QAction(tr("Cancel Connection"), this);
  mpCancelConnectionAction->setStatusTip(tr("Cancels the current connection"));
  connect(mpCancelConnectionAction, &QAction::triggered, this, &GraphicsView::cancelConnection);
  // set initial state Action
  mpSetInitialStateAction = new QAction(tr("Set Initial State"), this);
  mpSetInitialStateAction->setStatusTip(tr("Sets the state as initial state"));
  connect(mpSetInitialStateAction, &QAction::triggered, this, &GraphicsView::setInitialState);
  // cancel transition Action
  mpCancelTransitionAction = new QAction(tr("Cancel Transition"), this);
  mpCancelTransitionAction->setStatusTip(tr("Cancels the current transition"));
  connect(mpCancelTransitionAction, &QAction::triggered, this, &GraphicsView::cancelTransition);
  // create new model from selection Action
  mpCreateModelFromSelectionAction = new QAction(tr("Create New Model from Selection"), this);
  mpCreateModelFromSelectionAction->setStatusTip(tr("Moves the selected items to a new model and connects it through new connectors"));
  connect(mpCreateModelFromSelectionAction, &QAction::triggered, this, QOverload<>::of(&GraphicsView::createModelFromSelection));
}

/*!
 * \brief GraphicsView::isItemDroppedOnItself
 * Checks if item is dropped on itself.
 * \param pLibraryTreeItem
 * \return
 */
bool GraphicsView::isClassDroppedOnItself(LibraryTreeItem *pLibraryTreeItem)
{
  OptionsDialog *pOptionsDialog = OptionsDialog::instance();
  if (mpModelWidget->getLibraryTreeItem()->getNameStructure().compare(pLibraryTreeItem->getNameStructure()) == 0) {
    if (pOptionsDialog->getNotificationsPage()->getItemDroppedOnItselfCheckBox()->isChecked()) {
      NotificationsDialog *pNotificationsDialog = new NotificationsDialog(NotificationsDialog::ItemDroppedOnItself,
                                                                          NotificationsDialog::InformationIcon,
                                                                          MainWindow::instance());
      pNotificationsDialog->exec();
    }
    return true;
  }
  return false;
}

/*!
 * \brief GraphicsView::isAnyItemSelectedAndEditable
 * If the class is system library then returns false.
 * Checks all the selected items. If the selected item is not inherited then returns true otherwise false.
 * \param key
 * \return
 */
bool GraphicsView::isAnyItemSelectedAndEditable(int key)
{
  if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) {
    return false;
  }
  if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
    if (mpModelWidget->getLibraryTreeItem()->isComponentElement()) {
      switch (key) {
        case Qt::Key_Delete:
        case Qt::Key_R: // rotate
        case Qt::Key_H: // horizontal flip
        case Qt::Key_V: // vertical flip
          return false;
        default:
          break;
      }
    }
  }
  bool selectedAndEditable = false;
  QList<QGraphicsItem*> selectedItems = scene()->selectedItems();
  for (int i = 0 ; i < selectedItems.size() ; i++) {
    // check the selected components.
    Element *pComponent = dynamic_cast<Element*>(selectedItems.at(i));
    if (pComponent && !pComponent->isInheritedElement()) {
      return true;
    }
    // check the selected connections and shapes.
    ShapeAnnotation *pShapeAnnotation = dynamic_cast<ShapeAnnotation*>(selectedItems.at(i));
    if (pShapeAnnotation && !pShapeAnnotation->isInheritedShape()) {
      LineAnnotation *pLineAnnotation = dynamic_cast<LineAnnotation*>(pShapeAnnotation);
      // if the shape is connection line then we only return true for certain cases.
      if (pLineAnnotation && pLineAnnotation->isConnection()) {
        switch (key) {
          case Qt::Key_Delete:
            selectedAndEditable = true;
            break;
          default:
            selectedAndEditable = false;
            break;
        }
      } else {
        return true;
      }
    }
  }
  return selectedAndEditable;
}

/*!
 * \brief GraphicsView::duplicateItems
 * Duplicates the selected items.
 * \param action
 */
void GraphicsView::duplicateItems(const QString &action)
{
  mpModelWidget->beginMacro(action);
  copyItems();
  QPointF position(mMergedCoordinateSystem.getHorizontalGridStep() * 5, mMergedCoordinateSystem.getVerticalGridStep() * 5);
  pasteItems(position);
  mpModelWidget->endMacro();
}

/*!
 * \brief GraphicsView::getComponentFromQGraphicsItem
 * \param pGraphicsItem
 * A QGraphicsItem can be a Element or a ShapeAnnotation inside a Element.
 * \return
 */
Element* GraphicsView::getElementFromQGraphicsItem(QGraphicsItem *pGraphicsItem)
{
  if (pGraphicsItem) {
    Element *pElement = dynamic_cast<Element*>(pGraphicsItem);
    if (!pElement && pGraphicsItem->parentItem()) {
      pElement = dynamic_cast<Element*>(pGraphicsItem->parentItem());
    }
    /* Do not check for OriginItem. The OriginItem can be drawn outside the component boundingRect.
     * Issue #16004
     */
    // if (!pElement) {
    //   OriginItem *pOriginItem = dynamic_cast<OriginItem*>(pGraphicsItem);
    //   if (pOriginItem) {
    //     pElement = pOriginItem->getElement();
    //   }
    // }
    return pElement;
  }
  return nullptr;
}

/*!
 * \brief GraphicsView::elementAtPosition
 * Returns the first Element at the position.
 * \param position
 * \return
 */
Element* GraphicsView::elementAtPosition(QPoint position)
{
  QList<QGraphicsItem*> graphicsItems = items(position);
  foreach (QGraphicsItem *pGraphicsItem, graphicsItems) {
    Element *pElement = getElementFromQGraphicsItem(pGraphicsItem);
    if (pElement) {
      return pElement->getRootParentElement();
    }
  }
  return 0;
}

/*!
 * \brief GraphicsView::connectorElementAtPosition
 * Returns the connector element at the position.
 * \param position
 * \return
 */
Element* GraphicsView::connectorElementAtPosition(QPoint position)
{
  /* Ticket:4215
   * Allow making connection from the connectors which are under some other shape or element.
   * itemAt() only returns the top level item.
   * Use items() to get all items at position and then return the first connector element from the list.
   */
  QList<QGraphicsItem*> graphicsItems = items(position);
  foreach (QGraphicsItem *pGraphicsItem, graphicsItems) {
    Element *pElement = getElementFromQGraphicsItem(pGraphicsItem);
    if (pElement) {
      Element *pRootElement = pElement->getRootParentElement();
      if (pRootElement && pRootElement->isSelected()) {
        return 0;
      } else if (pRootElement && !pRootElement->isSelected()) {
        // Issue #11310. If both root and element are connectors then use the root.
        if (pRootElement->isConnector() && pElement && pElement->isConnector()) {
          pElement = pRootElement;
        }
        if (MainWindow::instance()->getConnectModeAction()->isChecked() && isDiagramView() &&
            !(mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) &&
            (pElement->isConnector() ||
             (mpModelWidget->getLibraryTreeItem()->isSSP() &&
              (pElement->getLibraryTreeItem()->getOMSModelConnector()
               || pElement->isPort())))) {
          return pElement;
        }
      }
    }
  }
  return 0;
}

/*!
 * \brief GraphicsView::stateElementAtPosition
 * Returns the state element at the position.
 * \param position
 * \return
 */
Element* GraphicsView::stateElementAtPosition(QPoint position)
{
  QList<QGraphicsItem*> graphicsItems = items(position);
  foreach (QGraphicsItem *pGraphicsItem, graphicsItems) {
    Element *pElement = getElementFromQGraphicsItem(pGraphicsItem);
    if (pElement) {
      Element *pRootElement = pElement->getRootParentElement();
      if (pRootElement && !pRootElement->isSelected()) {
        // Issue #11310. If both root and element are connectors then use the root.
        if ((pRootElement->getModel() && pRootElement->getModel()->getAnnotation()->isState() &&
             pElement && pElement->getModel() && pElement->getModel()->getAnnotation()->isState())) {
          pElement = pRootElement;
        }
        if (MainWindow::instance()->getTransitionModeAction()->isChecked() && isDiagramView() &&
            !(mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) &&
            (pElement->getModel() && pElement->getModel()->getAnnotation()->isState())) {
          return pElement;
        }
      }
    }
  }
  return 0;
}

/*!
 * \brief GraphicsView::updateElementConnectorSizingParameter
 * Updates the Element's connectorSizing parameter via the modifier.
 * \param pGraphicsView
 * \param className
 * \param pElement
 * \param pConnectionLineAnnotation - the connection being added. It is counted also if it is not in the view yet.
 * \return
 */
bool GraphicsView::updateElementConnectorSizingParameter(GraphicsView *pGraphicsView, QString className, Element *pElement, LineAnnotation *pConnectionLineAnnotation)
{
  // if connectorSizing then set a new value for the connectorSizing parameter.
  if (pElement && pElement->isConnectorSizing()) {
    QStringList parameters = pElement->getAbsynArrayIndexes();
    if (!parameters.isEmpty()) {
      QString parameter = parameters.at(0);
      int numberOfElementConnections = pGraphicsView->numberOfElementConnections(pElement, pConnectionLineAnnotation);
      if (pConnectionLineAnnotation) {
        numberOfElementConnections += numberOfElementConnectionsInConnection(pElement, pConnectionLineAnnotation);
      }
      // if the connectorSizing parameter is in this class
      if (pGraphicsView->getModelWidget()->getModelInstance()->isParameterConnectorSizing(parameter)) {
        MainWindow::instance()->getOMCProxy()->setParameterValue(className, parameter, QString::number(numberOfElementConnections));
        return true;
      } else {
        QString modifierKey = QString("%1.%2").arg(pElement->getRootParentElement()->getName()).arg(parameter);
        if (pElement->isInheritedElement() && pElement->getModelComponent()) {
          MainWindow::instance()->getOMCProxy()->setExtendsModifierValueOld(className, pElement->getModelComponent()->getTopLevelParentElementName(),
                                                                            modifierKey, QString::number(numberOfElementConnections));
        } else {
          MainWindow::instance()->getOMCProxy()->setElementModifierValueOld(className, modifierKey, QString::number(numberOfElementConnections));
        }
        return true;
      }
    }
  }
  return false;
}

/*!  * \brief GraphicsView::getConnectorElement
 * Returns the element associated with a Connector.
 * \param pConnector
 */
Element* GraphicsView::getConnectorElement(ModelInstance::Connector *pConnector)
{
  QStringList elementList = pConnector->getNameParts();
  Element *element = nullptr;

  // Get element.
  if (elementList.size() > 0) {
    if (mpModelWidget->isElementMode() && mpModelWidget->getModelInstance()->getParentElement()) {
      QString relativeName = StringHandler::makeClassNameRelative(elementList.join('.'), mpModelWidget->getModelInstance()->getParentElement()->getQualifiedName());
      elementList = StringHandler::makeVariableParts(relativeName);
    }
    QString elementName = elementList.front();
    elementName = elementName.left(elementName.indexOf('['));
    element = getElementObject(elementName);
  }

  // Get connector element.
  Element *connectorElement = nullptr;
  if (element) {
    // If an element type is connector then we only get one item in elementList
    // Check the elementList
    // If conditional connector or condition is false or if type is missing then connect with the red cross box
    if (elementList.size() < 2 || element->isExpandableConnector() || !element->isCondition() || (element->getModel() && element->getModel()->isMissing())) {
      connectorElement = element;
    } else {
      // Look for port from the parent element
      QString elementName = elementList.at(1);
      elementName = elementName.left(elementName.indexOf('['));
      connectorElement = mpModelWidget->getConnectorElement(element, elementName);
    }
  }

  return connectorElement;
}

/*!
 * \brief GraphicsView::addConnection
 * Adds the connection to GraphicsView.
 * \param pElement
 * \param createConnector true when function is called from GraphicsView::createConnector
 */
void GraphicsView::addConnection(Element *pElement, bool createConnector)
{
  // When clicking the start element
  if (!isCreatingConnection()) {
    QPointF startPos;
    if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
      startPos = roundPoint(pElement->mapToScene(pElement->boundingRect().center()));
    } else {
      startPos = snapPointToGrid(pElement->mapToScene(pElement->boundingRect().center()));
    }
    mpConnectionLineAnnotation = new LineAnnotation(LineAnnotation::ConnectionType, pElement, this);
    setIsCreatingConnection(true);
    mpConnectionLineAnnotation->addPoint(startPos);
    mpConnectionLineAnnotation->addPoint(startPos);
    mpConnectionLineAnnotation->addPoint(startPos);
    /* Ticket:4196
     * If we are starting connection from expandable connector or (array && !connectorSizing) connector
     * then set the line thickness to 0.5
     */
    Element *pRootParentElement = pElement->getParentElement() ? pElement->getRootParentElement() : 0;
    if (pElement->isExpandableConnector()
        || (pElement->isArray() && !pElement->isConnectorSizing())
        || (pRootParentElement && (pRootParentElement->isExpandableConnector() || (pRootParentElement->isArray() && !pRootParentElement->isConnectorSizing())))) {
      mpConnectionLineAnnotation->setLineThickness(0.5);
    }
  } else { // When clicking the end element
    setIsCreatingConnection(false);
    mpConnectionLineAnnotation->setEndElement(pElement);
    // update the last point to the center of element
    QPointF newPos;
    if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
      newPos = roundPoint(pElement->mapToScene(pElement->boundingRect().center()));
    } else {
      newPos = snapPointToGrid(pElement->mapToScene(pElement->boundingRect().center()));
    }
    mpConnectionLineAnnotation->updateEndPoint(newPos);
    // check if connection is valid
    Element *pStartElement = mpConnectionLineAnnotation->getStartElement();
    MainWindow *pMainWindow = MainWindow::instance();
    if (pStartElement == pElement) {
      QMessageBox::information(pMainWindow, QString("%1 - %2").arg(Helper::applicationName, Helper::information), GUIMessages::getMessage(GUIMessages::SAME_COMPONENT_CONNECT), QMessageBox::Ok);
      removeCurrentConnection();
    } else {
      /* Ticket:4956
       * Only set the connection line thickness to 0.5 when both connectors are either expandable or (array && !connectorSizing).
       * Otherwise set it to 0.25 i.e., default.
       */
      Element *pStartRootParentElement = pStartElement->getParentElement() ? pStartElement->getRootParentElement() : 0;
      Element *pRootParentElement = pElement->getParentElement() ? pElement->getRootParentElement() : 0;

      if ((pStartElement->isExpandableConnector() || (pStartElement->isArray() && !pStartElement->isConnectorSizing())
           || (pStartRootParentElement && (pStartRootParentElement->isExpandableConnector() || (pStartRootParentElement->isArray() && !pStartRootParentElement->isConnectorSizing()))))
          && (pElement->isExpandableConnector() || (pElement->isArray() && !pElement->isConnectorSizing())
              || (pRootParentElement && (pRootParentElement->isExpandableConnector() || (pRootParentElement->isArray() && !pRootParentElement->isConnectorSizing()))))) {
        mpConnectionLineAnnotation->setLineThickness(0.5);
      } else {
        /* Ticket:4956
         * If the start connector is either expandable or array and the end connector is not then change the line color to end connector.
         */
        if ((pStartElement->isExpandableConnector() || pStartElement->isArray()
             || (pStartRootParentElement && (pStartRootParentElement->isExpandableConnector() || pStartRootParentElement->isArray())))
            && (!(pElement->isExpandableConnector() || pElement->isArray()
                || (pRootParentElement && (pRootParentElement->isExpandableConnector() || pRootParentElement->isArray()))))) {
          if (pElement->getModel()) {
            QVector<ModelInstance::Shape*> shapes = pElement->getModel()->getAnnotation()->getIconAnnotation()->getGraphics();
            if (!shapes.isEmpty()) {
              mpConnectionLineAnnotation->setLineColor(shapes.at(0)->getLineColor());
            } else if (pElement->getShapesList().size() > 0) {
              ShapeAnnotation *pShapeAnnotation = pElement->getShapesList().at(0);
              mpConnectionLineAnnotation->setLineColor(pShapeAnnotation->getLineColor());
            }
          }
        }
        mpConnectionLineAnnotation->setLineThickness(0.25);
      }
      // check if any of starting or ending elements are array
      bool showConnectionArrayDialog = false;
      if ((pStartElement->isExpandableConnector() || (pStartElement->isArray() && !pStartElement->isConnectorSizing())
           || (pStartRootParentElement && (pStartRootParentElement->isExpandableConnector() || (pStartRootParentElement->isArray() && !pStartRootParentElement->isConnectorSizing()))))
          || (pElement->isExpandableConnector() || (pElement->isArray() && !pElement->isConnectorSizing())
              || (pRootParentElement && (pRootParentElement->isExpandableConnector() || (pRootParentElement->isArray() && !pRootParentElement->isConnectorSizing()))))) {
        showConnectionArrayDialog = true;
      }
      // if connectorSizing annotation is set then don't show the CreateConnectionDialog
      if (showConnectionArrayDialog) {
        CreateConnectionDialog *pConnectionArray = new CreateConnectionDialog(this, mpConnectionLineAnnotation, createConnector, MainWindow::instance());
        // if user cancels the array connection
        if (!pConnectionArray->exec()) {
          removeCurrentConnection();
        }
      } else {
        QString startElementName = getConnectorName(pStartElement);
        QString endElementName = getConnectorName(pElement);
        mpConnectionLineAnnotation->setStartElementName(startElementName);
        mpConnectionLineAnnotation->setEndElementName(endElementName);
        if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
          addConnectionToView(mpConnectionLineAnnotation, false);
          if (addConnectionToClass(mpConnectionLineAnnotation)) {
            mpModelWidget->createOMSimulatorUndoCommand(QString("Add OMS Connection connect(%1, %2)").arg(mpConnectionLineAnnotation->getStartElementName(),
                                                                                                          mpConnectionLineAnnotation->getEndElementName()));
            mpModelWidget->updateModelText();
          } else {
            removeCurrentConnection();
          }
        } else {
          if (!connectionExists(startElementName, endElementName, false)) {
            /* Issue #12163. Do not check connection validity when called from GraphicsView::createConnector
             * GraphicsView::createConnector creates an incomplete connector. We do this for performance reasons. Avoid calling getModelInstance API.
             * We know for sure that both connectors are compatible in this case so its okay not to check for validity.
             */
            if (createConnector) {
              addConnectionToView(mpConnectionLineAnnotation, false);
              addConnectionToClass(mpConnectionLineAnnotation);
            } else if (!addConnectionHelper(mpConnectionLineAnnotation)) {
              removeCurrentConnection();
            }
          } else {
            removeCurrentConnection();
          }
        }
      }
    }
    // Once we are done creating the connection then we should set mpConnectionLineAnnotation to 0.
    mpConnectionLineAnnotation = 0;
  }
}

/*!
 * \brief GraphicsView::removeCurrentConnection
 * Removes the current connecting connector from the model.
 */
void GraphicsView::removeCurrentConnection()
{
  setIsCreatingConnection(false);
  deleteConnectionFromList(mpConnectionLineAnnotation);
  removeItem(mpConnectionLineAnnotation);
  if (mpConnectionLineAnnotation) {
    mpConnectionLineAnnotation->deleteLater();
    mpConnectionLineAnnotation = 0;
  }
}

void GraphicsView::addTransition(Element *pComponent)
{
  // When clicking the start state
  if (!isCreatingTransition()) {
    QPointF startPos = snapPointToGrid(pComponent->mapToScene(pComponent->boundingRect().center()));
    mpTransitionLineAnnotation = new LineAnnotation(LineAnnotation::TransitionType, pComponent, this);
    mpTransitionLineAnnotation->getTextAnnotation()->setVisible(false);
    setIsCreatingTransition(true);
    mpTransitionLineAnnotation->addPoint(startPos);
    mpTransitionLineAnnotation->addPoint(startPos);
    mpTransitionLineAnnotation->addPoint(startPos);
  } else if (isCreatingTransition()) { // When clicking the end state
    setIsCreatingTransition(false);
    mpTransitionLineAnnotation->setEndElement(pComponent);
    // Remove reduntant points so that Liang Barsky algorithm can work well.
    mpTransitionLineAnnotation->removeRedundantPointsGeometriesAndCornerItems();
    QVector<QPointF> points = mpTransitionLineAnnotation->getPoints();
    // Find the start state intersection point.
    QRectF sceneRectF = mpTransitionLineAnnotation->getStartElement()->sceneBoundingRect();
    QList<QPointF> newPos = Utilities::liangBarskyClipper(sceneRectF.topLeft().x(), sceneRectF.topLeft().y(),
                                                          sceneRectF.bottomRight().x(), sceneRectF.bottomRight().y(),
                                                          points.at(0).x(), points.at(0).y(),
                                                          points.at(1).x(), points.at(1).y());
    mpTransitionLineAnnotation->updateStartPoint(snapPointToGrid(newPos.at(1)));
    // Find the end state intersection point.
    sceneRectF = pComponent->sceneBoundingRect();
    newPos = Utilities::liangBarskyClipper(sceneRectF.topLeft().x(), sceneRectF.topLeft().y(),
                                           sceneRectF.bottomRight().x(), sceneRectF.bottomRight().y(),
                                           points.at(points.size() - 2).x(), points.at(points.size() - 2).y(),
                                           points.at(points.size() - 1).x(), points.at(points.size() - 1).y());
    mpTransitionLineAnnotation->updateEndPoint(snapPointToGrid(newPos.at(0)));
    mpTransitionLineAnnotation->update();
    // check if connection is valid
    Element *pStartComponent = mpTransitionLineAnnotation->getStartElement();
    if (pStartComponent == pComponent) {
      QMessageBox::information(MainWindow::instance(), QString(Helper::applicationName).append(" - ").append(Helper::information),
                               GUIMessages::getMessage(GUIMessages::SAME_COMPONENT_CONNECT), QMessageBox::Ok);
      removeCurrentTransition();
    } else {
      QString startComponentName, endComponentName;
      if (pStartComponent->getParentElement()) {
        startComponentName = QString(pStartComponent->getRootParentElement()->getName()).append(".").append(pStartComponent->getName());
      } else {
        startComponentName = pStartComponent->getName();
      }
      if (pComponent->getParentElement()) {
        endComponentName = QString(pComponent->getRootParentElement()->getName()).append(".").append(pComponent->getName());
      } else {
        endComponentName = pComponent->getName();
      }
      mpTransitionLineAnnotation->setStartElementName(startComponentName);
      mpTransitionLineAnnotation->setEndElementName(endComponentName);
      CreateOrEditTransitionDialog *pCreateOrEditTransitionDialog = new CreateOrEditTransitionDialog(this, mpTransitionLineAnnotation, false, MainWindow::instance());
      if (!pCreateOrEditTransitionDialog->exec()) {
        removeCurrentTransition();
      }
    }
    // Once we are done creating the transition then we should set mpTransitionLineAnnotation to 0.
    mpTransitionLineAnnotation = 0;
  }
}

/*!
 * \brief GraphicsView::removeCurrentTransition
 * Removes the current connecting transition from the model.
 */
void GraphicsView::removeCurrentTransition()
{
  setIsCreatingTransition(false);
  deleteTransitionFromList(mpTransitionLineAnnotation);
  removeItem(mpTransitionLineAnnotation);
  if (mpTransitionLineAnnotation) {
    mpTransitionLineAnnotation->deleteLater();
    mpTransitionLineAnnotation = 0;
  }
}

/*!
 * \brief GraphicsView::deleteConnection
 * Deletes the connection from the class.
 * \param pConnectionLineAnnotation - is a pointer to the connection to delete.
 */
void GraphicsView::deleteConnection(LineAnnotation *pConnectionLineAnnotation)
{
  deleteConnectionFromClass(pConnectionLineAnnotation);
}

/*!
 * \brief GraphicsView::deleteTransition
 * Deletes the transition from the class.
 * \param pTransitionLineAnnotation - is a pointer to the transition to delete.
 */
void GraphicsView::deleteTransition(LineAnnotation *pTransitionLineAnnotation)
{
  pTransitionLineAnnotation->setSelected(false);
  removeTransitionFromView(pTransitionLineAnnotation);
  deleteTransitionFromClass(pTransitionLineAnnotation);
}

/*!
 * \brief GraphicsView::deleteInitialState
 * Deletes an initial state from the class.
 * \param pInitialLineAnnotation - is a pointer to the initial state to delete.
 */
void GraphicsView::deleteInitialState(LineAnnotation *pInitialLineAnnotation)
{
  pInitialLineAnnotation->setSelected(false);
  removeInitialStateFromView(pInitialLineAnnotation);
  deleteInitialStateFromClass(pInitialLineAnnotation);
}

//! Resets zoom factor to 100%.
//! @see zoomIn()
//! @see zoomOut()
void GraphicsView::resetZoom()
{
  resetTransform();
  scale(1.0, -1.0);
  setIsCustomScale(false);
  resizeEvent(new QResizeEvent(QSize(0,0), QSize(0,0)));
}

/*!
 * \brief GraphicsView::scaleUnderMouse
 * Scales the view towards the mouse cursor, or towards the view center when the cursor is not over the view.
 * \param factor
 */
void GraphicsView::scaleUnderMouse(qreal factor)
{
  const ViewportAnchor anchor = transformationAnchor();
  setTransformationAnchor(QGraphicsView::AnchorUnderMouse);
  scale(factor, factor);
  setTransformationAnchor(anchor);
}

//! Increases zoom factor by 12%.
//! @see resetZoom()
//! @see zoomOut()
void GraphicsView::zoomIn()
{
  // zoom in limitation max: 1000%
  if (transform().m11() < 34 && transform().m22() > -34) {
    setIsCustomScale(true);
    scaleUnderMouse(1.12);
  }
}

//! Decreases zoom factor by 12%.
//! @see resetZoom()
//! @see zoomIn()
void GraphicsView::zoomOut()
{
  // zoom out limitation min: 10%
  if (transform().m11() > 0.2 && transform().m22() < -0.2) {
    setIsCustomScale(true);
    scaleUnderMouse(1/1.12);
  }
}

/*!
 * \brief GraphicsView::selectAll
 * Selects all shapes, components and connectors.
 */
void GraphicsView::selectAll()
{
  foreach (QGraphicsItem *pGraphicsItem, items()) {
    pGraphicsItem->setSelected(true);
  }
}

/*!
 * \brief GraphicsView::cutItems
 * Slot activated when mpCutAction triggered SIGNAL is raised.
 */
void GraphicsView::cutItems()
{
  copyItems(true);
}

/*!
 * \brief GraphicsView::copyItems
 * Slot activated when mpCopyAction triggered SIGNAL is raised.
 */
void GraphicsView::copyItems()
{
  copyItems(false);
}

/*!
 * \brief GraphicsView::copyItems
 * Copies the selected items to the clipboard.
 * \param cut - flag to know if we should cut the items or not.
 */
void GraphicsView::copyItems(bool cut)
{
  /* Issue #9515
   * scene()->selectedItems() returns a list of all currently selected items. The items are returned in no particular order.
   * So use items() instead and then check which items are selected.
   */
  QList<QGraphicsItem*> selectedItems = scene()->selectedItems();
  QList<QGraphicsItem*> itemsList = items();
  if (!selectedItems.isEmpty()) {
    QStringList components, connections, shapes, shapesOMC, allItems;
    QJsonArray componentsJsonArray, connectionsJsonArray;
    for (int i = itemsList.size() - 1 ; i >= 0 ; i--) {
      if (itemsList.at(i)->isSelected()) {
        if (Element *pElement = dynamic_cast<Element*>(itemsList.at(i))) {
          components << pElement->getModelComponent()->toString(false, true) % " " % "annotation(" % pElement->getPlacementAnnotation(true) % ");";
          // component JSON
          QJsonObject componentJsonObject;
          componentJsonObject.insert(QLatin1String("classname"), pElement->getClassName());
          componentJsonObject.insert(QLatin1String("name"), pElement->getName());
          componentJsonObject.insert(QLatin1String("connector"), pElement->isConnector());
          componentJsonObject.insert(QLatin1String("placement"), pElement->getOMCPlacementAnnotation(QPointF(0, 0)));
          componentsJsonArray.append(componentJsonObject);
        } else if (ShapeAnnotation *pShapeAnnotation = dynamic_cast<ShapeAnnotation*>(itemsList.at(i))) {
          LineAnnotation *pLineAnnotation = dynamic_cast<LineAnnotation*>(itemsList.at(i));
          if (pLineAnnotation && pLineAnnotation->isConnection()) {
            // Only consider the connection for copying if both the start and the end components are selected.
            if (pLineAnnotation->getStartElement()->getRootParentElement()->isSelected() && pLineAnnotation->getEndElement()->getRootParentElement()->isSelected()) {
              connections << "connect(" % pLineAnnotation->getStartElementName() % ", " % pLineAnnotation->getEndElementName() % ") annotation ("
                             % pLineAnnotation->getShapeAnnotation() % ");";
              // connection JSON
              QJsonObject connectionJsonObject;
              connectionJsonObject.insert(QLatin1String("from"), pLineAnnotation->getStartElementName());
              connectionJsonObject.insert(QLatin1String("to"), pLineAnnotation->getEndElementName());
              connectionJsonObject.insert(QLatin1String("annotation"), pLineAnnotation->getOMCShapeAnnotationWithShapeName());
              connectionsJsonArray.append(connectionJsonObject);
            }
          } else {
            shapes << pShapeAnnotation->getShapeAnnotation();
            shapesOMC << pShapeAnnotation->getOMCShapeAnnotationWithShapeName();
          }
        }
      }
    }

    QJsonObject jsonObject;
    jsonObject.insert(QLatin1String("components"), componentsJsonArray);
    jsonObject.insert(QLatin1String("connections"), connectionsJsonArray);
    QJsonDocument jsonDocument(jsonObject);
    QByteArray json = jsonDocument.toJson(QJsonDocument::Compact);

    const QString view = isIconView() ? "Icon" : "Diagram";
    QString annotation;
    if (!shapes.isEmpty()) {
      annotation = "annotation (" % view % "(graphics={" % shapes.join(", ") % "}));";
    }

    if (!connections.isEmpty()) {
      connections.prepend("equation");
    }

    allItems << components << connections << annotation;
    QString allItemsStr = allItems.join("\n");
    if (!allItemsStr.isEmpty() && QApplication::clipboard()) { // do not push empty strings to the clipboard.
      QMimeData *pMimeData = new QMimeData;
      pMimeData->setText(allItemsStr);
      pMimeData->setData(Helper::cutCopyPasteFormat, allItemsStr.toUtf8());

      if (!json.isEmpty()) {
        pMimeData->setData(cutCopyPasteComponentsConnectionsFormat, json);
      }
      if (!components.isEmpty()) {
        const QString componentsStr = components.join("\n");
        pMimeData->setData(cutCopyPasteComponentsFormat, componentsStr.toUtf8());
      }
      if (!connections.isEmpty()) {
        const QString connectionsStr = connections.join("\n");
        pMimeData->setData(cutCopyPasteConnectionsFormat, connectionsStr.toUtf8());
      }
      if (!shapes.isEmpty()) {
        const QString shapesStr = shapes.join(", ");
        pMimeData->setData(cutCopyPasteShapesFormat, shapesStr.toUtf8());
      }
      if (!shapesOMC.isEmpty()) {
        const QString shapesStr = shapesOMC.join(", ");
        pMimeData->setData(cutCopyPasteShapesOMCFormat, shapesStr.toUtf8());
      }
      // save the copied items bounding rect
      MainWindow::instance()->getModelWidgetContainer()->mCopiedItemsBoundingRect = mapToScene(itemsBoundingRect(true).toAlignedRect()).boundingRect().toRect();
      // save the current cursor position
      MainWindow::instance()->getModelWidgetContainer()->mCursorPositionAtCopy = mapToScene(mapFromGlobal(QCursor::pos()));
      QApplication::clipboard()->setMimeData(pMimeData);
      // if cut flag is set
      if (cut) {
        deleteItems();
      }
    }
  }
}

/*!
 * \brief GraphicsView::modelicaGraphicsViewContextMenu
 * Creates a context menu for Modelica class.
 * \param pMenu
 */
void GraphicsView::modelicaGraphicsViewContextMenu(QMenu *pMenu)
{
  if (!isVisualizationView()) {
    QMenu *pExportMenu = pMenu->addMenu(Helper::exportt);
    pExportMenu->addAction(MainWindow::instance()->getExportToClipboardAction());
    pExportMenu->addAction(MainWindow::instance()->getExportAsImageAction());
    pExportMenu->addAction(MainWindow::instance()->getExportToOMNotebookAction());
    pMenu->addSeparator();
    bool isSystemLibrary = mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView();
    mpPasteAction->setEnabled(!isSystemLibrary
                              && QApplication::clipboard()->mimeData()
                              && QApplication::clipboard()->mimeData()->hasFormat(Helper::cutCopyPasteFormat));
    pMenu->addAction(mpPasteAction);
    pMenu->addSeparator();
    pMenu->addAction(MainWindow::instance()->getPrintModelAction());
    pMenu->addSeparator();
  }
  pMenu->addAction(mpParametersAction);
  pMenu->addSeparator();
  pMenu->addAction(mpPropertiesAction);
}

/*!
 * \brief GraphicsView::modelicaOneShapeContextMenu
 * Creates a context menu for Modelica class when one shape is right clicked.
 * \param pShapeAnnotation
 * \param pMenu
 */
void GraphicsView::modelicaOneShapeContextMenu(ShapeAnnotation *pShapeAnnotation, QMenu *pMenu)
{
  LineAnnotation *pLineAnnotation = dynamic_cast<LineAnnotation*>(pShapeAnnotation);
  pMenu->addAction(pShapeAnnotation->getShapePropertiesAction());
  pMenu->addSeparator();
  pMenu->addAction(mpDeleteAction);
  pMenu->addSeparator();
  pMenu->addAction(mpCutAction);
  pMenu->addAction(mpCopyAction);
  if (pLineAnnotation && pLineAnnotation->isTransition()) {
    pMenu->addSeparator();
    pMenu->addAction(pShapeAnnotation->getEditTransitionAction());
  }
  if (pLineAnnotation && pLineAnnotation->isLineShape()) {
    pMenu->addSeparator();
    pMenu->addAction(mpManhattanizeAction);
  }
  if (!pLineAnnotation || pLineAnnotation->isLineShape()) {
    pMenu->addAction(mpDuplicateAction);
    pMenu->addSeparator();
    pMenu->addAction(mpRotateClockwiseAction);
    pMenu->addAction(mpRotateAntiClockwiseAction);
    pMenu->addSeparator();
    pMenu->addAction(mpBringToFrontAction);
    pMenu->addAction(mpBringForwardAction);
    pMenu->addAction(mpSendToBackAction);
    pMenu->addAction(mpSendBackwardAction);
  }
}

/*!
 * \brief GraphicsView::modelicaOneComponentContextMenu
 * Creates a context menu for Modelica class when one component is right clicked.
 * \param pComponent
 * \param pMenu
 */
void GraphicsView::modelicaOneComponentContextMenu(Element *pComponent, QMenu *pMenu)
{
  pMenu->addAction(pComponent->getParametersAction());
  pMenu->addAction(pComponent->getAttributesAction());
  pMenu->addSeparator();
  pMenu->addAction(pComponent->getShowElementAction());
  pMenu->addSeparator();
  pMenu->addAction(pComponent->getOpenClassAction());
  pMenu->addSeparator();
  pMenu->addAction(mpDeleteAction);
  pMenu->addSeparator();
  pMenu->addAction(mpCutAction);
  pMenu->addAction(mpCopyAction);
  pMenu->addAction(mpDuplicateAction);
  pMenu->addSeparator();
  pMenu->addAction(mpRotateClockwiseAction);
  pMenu->addAction(mpRotateAntiClockwiseAction);
  pMenu->addAction(mpFlipHorizontalAction);
  pMenu->addAction(mpFlipVerticalAction);
  if (isDiagramView()) {
    pMenu->addSeparator();
    pMenu->addAction(mpCreateModelFromSelectionAction);
  }
}

/*!
 * \brief GraphicsView::modelicaMultipleItemsContextMenu
 * Creates a context menu for Modelica class when multiple items are right clicked.
 * \param pMenu
 */
void GraphicsView::modelicaMultipleItemsContextMenu(QMenu *pMenu)
{
  pMenu->addAction(mpDeleteAction);
  pMenu->addSeparator();
  pMenu->addAction(mpCutAction);
  pMenu->addAction(mpCopyAction);
  pMenu->addAction(mpDuplicateAction);
  pMenu->addSeparator();
  pMenu->addAction(mpRotateClockwiseAction);
  pMenu->addAction(mpRotateAntiClockwiseAction);
  if (isDiagramView()) {
    pMenu->addSeparator();
    pMenu->addAction(mpCreateModelFromSelectionAction);
  }
}

/*!
 * \brief GraphicsView::omsGraphicsViewContextMenu
 * Creates a context menu for OMSimulator model.
 * \param pMenu
 */
void GraphicsView::omsGraphicsViewContextMenu(QMenu *pMenu)
{
  mpPropertiesAction->setEnabled(!mpModelWidget->getLibraryTreeItem()->isSystemLibrary());
  QMenu *pExportMenu = pMenu->addMenu(Helper::exportt);
  pExportMenu->addAction(MainWindow::instance()->getExportToClipboardAction());
  pExportMenu->addAction(MainWindow::instance()->getExportAsImageAction());
  pMenu->addSeparator();
  pMenu->addAction(MainWindow::instance()->getPrintModelAction());
  pMenu->addSeparator();
  if (mpModelWidget->getLibraryTreeItem()->isTopLevel() || mpModelWidget->getLibraryTreeItem()->isSystemElement()) {
    pMenu->addSeparator();
    pMenu->addAction(MainWindow::instance()->getAddSystemAction());
    if (mpModelWidget->getLibraryTreeItem()->isTopLevel()) {
      pMenu->addSeparator();
      pMenu->addAction(mpPropertiesAction);
    }
  }
  if (mpModelWidget->getLibraryTreeItem()->isSystemElement() || mpModelWidget->getLibraryTreeItem()->isComponentElement()) {
    pMenu->addSeparator();
    pMenu->addAction(MainWindow::instance()->getAddOrEditIconAction());
    pMenu->addAction(MainWindow::instance()->getDeleteIconAction());
    pMenu->addSeparator();
    pMenu->addAction(MainWindow::instance()->getAddConnectorAction());
    if (mpModelWidget->getLibraryTreeItem()->isSystemElement()) {
      pMenu->addSeparator();
      pMenu->addAction(MainWindow::instance()->getAddSubModelAction());
      pMenu->addSeparator();
      pMenu->addAction(mpPropertiesAction);
    }
  }
}

/*!
 * \brief GraphicsView::omsOneShapeContextMenu
 * Creates a context menu for OMSimulator model when one shape is right clicked.
 * \param pShapeAnnotation
 * \param pMenu
 */
void GraphicsView::omsOneShapeContextMenu(ShapeAnnotation *pShapeAnnotation, QMenu *pMenu)
{
  BitmapAnnotation *pBitmapAnnotation = dynamic_cast<BitmapAnnotation*>(pShapeAnnotation);
  if (pBitmapAnnotation && mpModelWidget->getLibraryTreeItem()->getOMSModelElement()) {
    pMenu->addAction(MainWindow::instance()->getAddOrEditIconAction());
    pMenu->addAction(MainWindow::instance()->getDeleteIconAction());
  }
}

/*!
 * \brief GraphicsView::omsOneComponentContextMenu
 * Creates a context menu for OMSimulator model when one component is right clicked.
 * \param pComponent
 * \param pMenu
 */
void GraphicsView::omsOneComponentContextMenu(Element *pComponent, QMenu *pMenu)
{
  if (pComponent->getLibraryTreeItem() && (pComponent->getLibraryTreeItem()->isSystemElement() || pComponent->getLibraryTreeItem()->isComponentElement())) {
    pMenu->addAction(pComponent->getElementPropertiesAction());
  }
  pMenu->addSeparator();
  pMenu->addAction(mpDeleteAction);
  pMenu->addSeparator();
  pMenu->addAction(mpRotateClockwiseAction);
  pMenu->addAction(mpRotateAntiClockwiseAction);
  pMenu->addAction(mpFlipHorizontalAction);
  pMenu->addAction(mpFlipVerticalAction);
  if (pComponent->getLibraryTreeItem() && pComponent->getLibraryTreeItem()->isComponentElement()) {
    pMenu->addSeparator();
    pMenu->addAction(pComponent->getReplaceSubModelAction());
  }
}

/*!
 * \brief GraphicsView::omsMultipleItemsContextMenu
 * Creates a context menu for OMSimulator model when multiple items are right clicked.
 * \param pMenu
 */
void GraphicsView::omsMultipleItemsContextMenu(QMenu *pMenu)
{
  pMenu->addAction(mpDeleteAction);
  pMenu->addSeparator();
  pMenu->addAction(mpRotateClockwiseAction);
  pMenu->addAction(mpRotateAntiClockwiseAction);
  pMenu->addAction(mpFlipHorizontalAction);
  pMenu->addAction(mpFlipVerticalAction);
}

/*!
 * \brief GraphicsView::getCoordinateSystemAndGraphics
 * Makes a list of coordinateSystem values and a list of graphical shapes.
 * \param coOrdinateSystemList
 * \param graphicsList
 */
void GraphicsView::getCoordinateSystemAndGraphics(QStringList &coOrdinateSystemList, QStringList &graphicsList)
{
  // coordinate system
  if (mCoordinateSystem.hasExtent()) {
    ExtentAnnotation extent = mCoordinateSystem.getExtent();
    qreal x1 = extent.at(0).x();
    qreal y1 = extent.at(0).y();
    qreal x2 = extent.at(1).x();
    qreal y2 = extent.at(1).y();
    coOrdinateSystemList.append(QString("extent={{%1, %2}, {%3, %4}}").arg(x1).arg(y1).arg(x2).arg(y2));
  }
  // add the preserveAspectRatio
  if (mCoordinateSystem.hasPreserveAspectRatio()) {
    coOrdinateSystemList.append(QString("preserveAspectRatio=%1").arg(mCoordinateSystem.getPreserveAspectRatio() ? "true" : "false"));
  }
  // add the initial scale
  if (mCoordinateSystem.hasInitialScale()) {
    coOrdinateSystemList.append(QString("initialScale=%1").arg(mCoordinateSystem.getInitialScale().toQString()));
  }
  // add the grid
  if (mCoordinateSystem.hasGrid()) {
    PointAnnotation grid = mCoordinateSystem.getGrid();
    coOrdinateSystemList.append(QString("grid={%1, %2}").arg(grid.x()).arg(grid.y()));
  }
  // graphics annotations
  if (mShapesList.size() > 0) {
    foreach (ShapeAnnotation *pShapeAnnotation, mShapesList) {
      /* Don't add the inherited shape to the addClassAnnotation. */
      if (!pShapeAnnotation->isInheritedShape()) {
        graphicsList.append(pShapeAnnotation->getShapeAnnotation());
      }
    }
  }
}

/*!
 * \brief GraphicsView::pasteItems
 * Slot activated when mpPasteAction triggered SIGNAL is raised.
 * Reads the items from the clipboard and adds them to the view.
 * \param positionOffset - positionOffset to use as offset instead of cursor position.
 * Use cursor position when positionOffset is null.
 */
void GraphicsView::pasteItems(QPointF positionOffset)
{
  QClipboard *pClipboard = QApplication::clipboard();
  if (pClipboard && pClipboard->mimeData() && pClipboard->mimeData()->hasFormat(Helper::cutCopyPasteFormat)) {
    ModelInfo oldModelInfo = mpModelWidget->createModelInfo();

    QJsonObject jsonObject;
    if (pClipboard->mimeData()->hasFormat(cutCopyPasteComponentsConnectionsFormat)) {
      const QByteArray json = pClipboard->mimeData()->data(cutCopyPasteComponentsConnectionsFormat);
      QJsonParseError jsonParserError;
      QJsonDocument jsonDocument = QJsonDocument::fromJson(json, &jsonParserError);
      if (jsonDocument.isNull()) {
        MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                              QString("Failed to parse json %1 for pasting with error %2.")
                                                              .arg(json, jsonParserError.errorString()), Helper::scriptingKind, Helper::errorLevel));
      } else {
        jsonObject = jsonDocument.object();
      }
    }

    QStringList allItems;
    if (pClipboard->mimeData()->hasFormat(cutCopyPasteComponentsFormat)) {
      allItems << pClipboard->mimeData()->data(cutCopyPasteComponentsFormat);
    }

    if (pClipboard->mimeData()->hasFormat(cutCopyPasteConnectionsFormat)) {
      allItems << pClipboard->mimeData()->data(cutCopyPasteConnectionsFormat);
    }

    QString shapes;
    if (pClipboard->mimeData()->hasFormat(cutCopyPasteShapesFormat)) {
      shapes = pClipboard->mimeData()->data(cutCopyPasteShapesFormat);
    }

    QString shapesOMC;
    if (pClipboard->mimeData()->hasFormat(cutCopyPasteShapesOMCFormat)) {
      shapesOMC = pClipboard->mimeData()->data(cutCopyPasteShapesOMCFormat);
    }

    if (!shapes.isEmpty()) {
      const QString view = isIconView() ? "Icon" : "Diagram";
      allItems << "annotation (" % view % "(graphics={" % shapes % "}));";
    }
    allItems.removeAll(QString(""));
    const QString allItemsStr = allItems.join("\n");
    /* If positionOffset is null then
     * Get the cursor position and see if it is changed since cut/copy
     * if its changed then calculate the offset
     * otherwise set cursorPosition to (0, 0) so loadClassContentString don't update positions.
     * If positionOffset is set then use it as offset. Then we got a call from duplicate actions.
     */
    QPointF cursorPosition;
    if (positionOffset.isNull()) {
      cursorPosition = mapToScene(mapFromGlobal(QCursor::pos()));
      QPointF cursorPositionAtCopy = MainWindow::instance()->getModelWidgetContainer()->mCursorPositionAtCopy;
      QRect copiedItemsBoundingRect = MainWindow::instance()->getModelWidgetContainer()->mCopiedItemsBoundingRect;
      if (!cursorPositionAtCopy.isNull() && cursorPositionAtCopy != cursorPosition) {
        cursorPosition = snapPointToGrid(cursorPosition - QPointF(copiedItemsBoundingRect.left(), copiedItemsBoundingRect.bottom()));
      } else {
        cursorPosition = QPointF(0, 0);
      }
    } else {
      cursorPosition = positionOffset;
    }
    // Load the text in the model.
    if (!allItemsStr.isEmpty() && MainWindow::instance()->getOMCProxy()->loadClassContentString(allItemsStr, mpModelWidget->getLibraryTreeItem()->getNameStructure(),
                                                                                                cursorPosition.x(), cursorPosition.y())) {
      // clear selected items before doing paste
      clearSelection();
      const QString action = "Paste items from clipboard";
      mpModelWidget->beginMacro(action);
      QList<Element*> newElements;
      QList<LineAnnotation*> newConnections;
      // add components
      if (jsonObject.contains("components")) {
        QJsonArray componentsArray = jsonObject.value("components").toArray();
        for (int i = 0; i < componentsArray.size(); ++i) {
          QJsonObject componentObject = componentsArray.at(i).toObject();
          const QString className = componentObject.value("classname").toString();
          const QString name = componentObject.value("name").toString();
          const bool connector = componentObject.value("connector").toBool();
          const QString placement = componentObject.value("placement").toString();
          const int numberOfElements = mElementsList.size();
          ModelInstance::Component *pComponent = GraphicsView::createModelInstanceComponent(mpModelWidget->getModelInstance(), name, className, connector);
          addElementToView(pComponent, false, false, false, QPointF(0, 0), placement, false);
          assert(mElementsList.size() > numberOfElements);
          newElements.append(mElementsList.last());
        }
      }
      // add connections
      if (jsonObject.contains("connections")) {
        QJsonArray connectionsArray = jsonObject.value("connections").toArray();
        for (int i = 0; i < connectionsArray.size(); ++i) {
          QJsonObject connectionObject = connectionsArray.at(i).toObject();
          // connection annotation
          QStringList shapesList = StringHandler::getStrings(connectionObject.value("annotation").toString());
          // Now parse the shapes available in list
          QString lineShape = "";
          foreach (QString shape, shapesList) {
            if (shape.startsWith("Line")) {
              lineShape = shape.mid(QString("Line").length());
              lineShape = StringHandler::removeFirstLastParentheses(lineShape);
              break;  // break the loop once we have got the line annotation.
            }
          }
          LineAnnotation *pConnectionLineAnnotation = new LineAnnotation(lineShape, 0, 0, this);
          // the start and end element of connection is added in ModelWidget::drawConnections() when the connection is updated
          pConnectionLineAnnotation->setStartElementName(connectionObject.value("from").toString());
          pConnectionLineAnnotation->setEndElementName(connectionObject.value("to").toString());
          // always add the connections to diagram layer.
          GraphicsView *pDiagramGraphicsView = mpModelWidget->getDiagramGraphicsView();
          pDiagramGraphicsView->addConnectionToView(pConnectionLineAnnotation, false);
          if (isDiagramView()) {
            newConnections.append(mConnectionsList.last());
          }
        }
      }
      // add shapes
      int existingShapesSize = mShapesList.size();
      QStringList shapesList = StringHandler::getStrings(shapesOMC);
      bool state = isAddClassAnnotationNeeded();
      mpModelWidget->drawModelIconDiagramShapes(shapesList, this, false);
      setAddClassAnnotationNeeded(state);
      ModelInfo newModelInfo = mpModelWidget->createModelInfo();
      mpModelWidget->getUndoStack()->push(new OMCUndoCommand(mpModelWidget->getLibraryTreeItem(), oldModelInfo, newModelInfo, action));
      // update the model text
      mpModelWidget->updateModelText();
      mpModelWidget->endMacro();
      // select the new pasted elements
      foreach (auto pElement, newElements) {
        pElement->setSelected(true);
      }
      // select the new pasted connections
      foreach (auto pConnectionLineAnnotation, newConnections) {
        pConnectionLineAnnotation->setSelected(true);
      }
      // select the new pasted shapes
      for (int i = existingShapesSize; i < mShapesList.size(); ++i) {
        mShapesList.at(i)->setSelected(true);
      }
    }
  }
}

/*!
 * \brief GraphicsView::clearSelection
 * Clears the selection of all shapes, components and connectors.
 * Selects the passed item if its valid.
 * \param pSelectGraphicsItem
 */
void GraphicsView::clearSelection(QGraphicsItem *pSelectGraphicsItem)
{
  foreach (QGraphicsItem *pGraphicsItem, items()) {
    pGraphicsItem->setSelected(false);
  }
  // only select the item if it is valid
  if (pSelectGraphicsItem) {
    pSelectGraphicsItem->setSelected(true);
  }
}

/*!
 * \brief GraphicsView::addClassAnnotation
 * Adds the annotation string of Icon and Diagram layer to the model. Also creates the model icon in the tree.
 * If some custom models are cross referenced then update them accordingly.
 */
void GraphicsView::addClassAnnotation()
{
  if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) {
    return;
  }
  QStringList coordinateSystemList;
  QStringList graphicsList;
  getCoordinateSystemAndGraphics(coordinateSystemList, graphicsList);
  // build the annotation string
  QString annotationString;
  QString viewType = isIconView() ? "Icon" : "Diagram";
  if (coordinateSystemList.size() > 0 && graphicsList.size() > 0) {
    annotationString = QString("annotate=%1(coordinateSystem=CoordinateSystem(%2), graphics={%3})").arg(viewType)
                       .arg(coordinateSystemList.join(",")).arg(graphicsList.join(","));
  } else if (coordinateSystemList.size() > 0) {
    annotationString = QString("annotate=%1(coordinateSystem=CoordinateSystem(%2))").arg(viewType).arg(coordinateSystemList.join(","));
  } else if (graphicsList.size() > 0) {
    annotationString = QString("annotate=%1(graphics={%2})").arg(viewType).arg(graphicsList.join(","));
  } else {
    annotationString = QString("annotate=%1()").arg(viewType);
  }
  // add the class annotation to model through OMC
  if (MainWindow::instance()->getOMCProxy()->addClassAnnotation(mpModelWidget->getLibraryTreeItem()->getNameStructure(), annotationString)) {
    /* When something is added/changed in the icon layer then update the LibraryTreeItem in the Library Browser */
    if (isIconView()) {
      mpModelWidget->getLibraryTreeItem()->handleIconUpdated();
    }
  } else {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, tr("Error in class annotation %1").arg(MainWindow::instance()->getOMCProxy()->getResult()),
                                                          Helper::scriptingKind, Helper::errorLevel));
  }
}

/*!
 * \brief GraphicsView::showParameters
 * Opens the ElementParameters dialog for a class.
 *
 */
void GraphicsView::showParameters()
{
  if (mpModelWidget->getLibraryTreeItem()->isModelica()) {
    MainWindow::instance()->getStatusBar()->showMessage(tr("Opening %1 parameters window").arg(mpModelWidget->getModelInstance()->getName()));
    MainWindow::instance()->getProgressBar()->setRange(0, 0);
    MainWindow::instance()->showProgressBar();
    ElementParameters *pElementParameters;
    if (mpModelWidget->isElementMode()) {
      bool inherited = false;
      if (mpModelWidget->getModelInstance()->getRootParentElement()) {
        inherited = mpModelWidget->getModelInstance()->getRootParentElement()->isExtend();
      }
      pElementParameters = new ElementParameters(mpModelWidget->getModelInstance()->getParentElement(), this, inherited, false, false, 0, 0, 0, MainWindow::instance());
    } else {
      pElementParameters = new ElementParameters(0, this, false, false, false, 0, 0, 0, MainWindow::instance());
    }
    MainWindow::instance()->hideProgressBar();
    MainWindow::instance()->getStatusBar()->clearMessage();
    pElementParameters->exec();
    pElementParameters->deleteLater();
  }
}

/*!
 * \brief GraphicsView::showGraphicsViewProperties
 * Opens the GraphicsViewProperties dialog.
 */
void GraphicsView::showGraphicsViewProperties()
{
  if (mpModelWidget->getLibraryTreeItem()->isModelica()) {
    GraphicsViewProperties *pGraphicsViewProperties = new GraphicsViewProperties(this);
    pGraphicsViewProperties->exec();
  } else if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
    ModelWidget *pModelWidget = 0;
    if (mpModelWidget->getLibraryTreeItem()->isTopLevel()) {
      if (mpModelWidget->getLibraryTreeItem()->childrenSize() > 0) {
        LibraryTreeItem *pSystemLibraryTreeItem = mpModelWidget->getLibraryTreeItem()->childAt(0);
        if (pSystemLibraryTreeItem && pSystemLibraryTreeItem->getModelWidget()) {
          pModelWidget = pSystemLibraryTreeItem->getModelWidget();
        }
      }
    } else {
      pModelWidget = mpModelWidget;
    }
    if (pModelWidget) {
      SystemSimulationInformationDialog *pSystemSimulationInformationDialog = new SystemSimulationInformationDialog(pModelWidget);
      pSystemSimulationInformationDialog->exec();
    }
  }
}

/*!
 * \brief GraphicsView::showRenameDialog
 * Opens the RenameItemDialog.
 */
void GraphicsView::showRenameDialog()
{
  RenameItemDialog *pRenameItemDialog;
  pRenameItemDialog = new RenameItemDialog(mpModelWidget->getLibraryTreeItem(), MainWindow::instance());
  pRenameItemDialog->exec();
}

/*!
 * \brief GraphicsView::manhattanizeItems
 * Manhattanize the selected items by emitting GraphicsView::manhattanize() SIGNAL.
 */
void GraphicsView::manhattanizeItems()
{
  mpModelWidget->beginMacro("Manhattanize");
  emit manhattanize();
  mpModelWidget->updateClassAnnotationIfNeeded();
  mpModelWidget->updateModelText();
  mpModelWidget->endMacro();
}

/*!
 * \brief GraphicsView::deleteItems
 * Deletes the selected items by emitting GraphicsView::deleteSignal() SIGNAL.
 */
void GraphicsView::deleteItems()
{
  // For SSP models the Python server owns the model state, so OMCUndoCommand (which restores
  // canvas state from a ModelInfo snapshot) cannot undo a delete — the Python server still
  // has the element removed and the canvas/server would be out of sync, causing a crash.
  // Instead use createOMSimulatorUndoCommand which snapshots via exportSnapshot and restores
  // via importSnapshot + reLoadOMSimulatorModel, keeping the Python server and canvas in sync.
  if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
    emit deleteSignal();
    mpModelWidget->createOMSimulatorUndoCommand(QStringLiteral("Delete items"));
    mpModelWidget->updateModelText();
    return;
  }
  mpModelWidget->beginMacro("Delete items");
  ModelInfo oldModelInfo = mpModelWidget->createModelInfo();
  emit deleteSignal();
  ModelInfo newModelInfo = mpModelWidget->createModelInfo();
  mpModelWidget->getUndoStack()->push(new OMCUndoCommand(mpModelWidget->getLibraryTreeItem(), oldModelInfo, newModelInfo, QString("Delete items"), true));
  mpModelWidget->updateClassAnnotationIfNeeded();
  mpModelWidget->updateModelText();
  mpModelWidget->endMacro();
}

/*!
 * \brief GraphicsView::duplicateItems
 * Slot activated when mpDuplicateAction triggered SIGNAL is raised.
 */
void GraphicsView::duplicateItems()
{
  duplicateItems("Duplicate by mouse");
}

/*!
 * \brief GraphicsView::bringToFront
 * Moves the selected shapes above all other shapes.
 */
void GraphicsView::bringToFront()
{
  QList<ShapeAnnotation*> shapes = mShapesList;
  std::stable_partition(shapes.begin(), shapes.end(), [](ShapeAnnotation *pShape) { return !pShape->isSelected(); });
  changeShapesOrder("Bring to front", shapes);
}

/*!
 * \brief GraphicsView::bringForward
 * Moves the selected shapes one level up.
 */
void GraphicsView::bringForward()
{
  QList<ShapeAnnotation*> shapes = mShapesList;
  for (int i = shapes.size() - 2 ; i >= 0 ; i--) {
    if (shapes.at(i)->isSelected() && !shapes.at(i + 1)->isSelected()) {
      shapes.swapItemsAt(i, i + 1);
    }
  }
  changeShapesOrder("Bring forward", shapes);
}

/*!
 * \brief GraphicsView::sendToBack
 * Moves the selected shapes below all other shapes.
 */
void GraphicsView::sendToBack()
{
  QList<ShapeAnnotation*> shapes = mShapesList;
  std::stable_partition(shapes.begin(), shapes.end(), [](ShapeAnnotation *pShape) { return pShape->isSelected(); });
  changeShapesOrder("Send to back", shapes);
}

/*!
 * \brief GraphicsView::sendBackward
 * Moves the selected shapes one level down.
 */
void GraphicsView::sendBackward()
{
  QList<ShapeAnnotation*> shapes = mShapesList;
  for (int i = 1 ; i < shapes.size() ; i++) {
    if (shapes.at(i)->isSelected() && !shapes.at(i - 1)->isSelected()) {
      shapes.swapItemsAt(i - 1, i);
    }
  }
  changeShapesOrder("Send backward", shapes);
}

/*!
 * \brief GraphicsView::rotateClockwise
 * Rotates the selected items clockwise by emitting GraphicsView::mouseRotateClockwise() SIGNAL.
 */
void GraphicsView::rotateClockwise()
{
  mpModelWidget->beginMacro("Rotate clockwise by mouse");
  emit mouseRotateClockwise();
  mpModelWidget->updateClassAnnotationIfNeeded();
  mpModelWidget->updateModelText();
  mpModelWidget->endMacro();
}

/*!
 * \brief GraphicsView::rotateAntiClockwise
 * Rotates the selected items anti clockwise by emitting GraphicsView::mouseRotateAntiClockwise() SIGNAL.
 */
void GraphicsView::rotateAntiClockwise()
{
  mpModelWidget->beginMacro("Rotate anti clockwise by mouse");
  emit mouseRotateAntiClockwise();
  mpModelWidget->updateClassAnnotationIfNeeded();
  mpModelWidget->updateModelText();
  mpModelWidget->endMacro();
}

/*!
 * \brief GraphicsView::flipHorizontal
 * Flips the selected items horizontally emitting GraphicsView::mouseFlipHorizontal() SIGNAL.
 */
void GraphicsView::flipHorizontal()
{
  mpModelWidget->beginMacro("Flip horizontal by mouse");
  emit mouseFlipHorizontal();
  mpModelWidget->updateClassAnnotationIfNeeded();
  mpModelWidget->updateModelText();
  mpModelWidget->endMacro();
}

/*!
 * \brief GraphicsView::flipVertical
 * Flips the selected items vertically emitting GraphicsView::mouseFlipVertical() SIGNAL.
 */
void GraphicsView::flipVertical()
{
  mpModelWidget->beginMacro("Flip vertical by mouse");
  emit mouseFlipVertical();
  mpModelWidget->updateClassAnnotationIfNeeded();
  mpModelWidget->updateModelText();
  mpModelWidget->endMacro();
}

/*!
 * \brief GraphicsView::showReplaceSubModelDialog
 * function that opens up the ReplaceSubModelDialog Dialog.
 */
void GraphicsView::showReplaceSubModelDialog(QString name)
{
  ReplaceSubModelDialog *pReplaceFMUDialog = new ReplaceSubModelDialog(this, name);
  pReplaceFMUDialog->exec();
}

/*!
 * \brief GraphicsView::addErrorTextShape
 * Creates and adds the error text shape to view when getModelInstance fails.
 */
void GraphicsView::addErrorTextShape()
{
  if (!mpErrorTextShapeAnnotation) {
    mpErrorTextShapeAnnotation = new TextAnnotation("", this);
    mpErrorTextShapeAnnotation->setOrigin(QPointF(0, 50));
    mpErrorTextShapeAnnotation->replaceExtent(0, QPointF(-100, 30));
    mpErrorTextShapeAnnotation->replaceExtent(1, QPointF(100, -30));
    mpErrorTextShapeAnnotation->setLineColor(Qt::red);
    mpErrorTextShapeAnnotation->setTextString(tr("The Modelica code of this model is invalid, so the graphics cannot be displayed."
                                                 "\nPlease check the Messages browser for error messages and possibly undo the latest changes with ctrl-z."));
    mpErrorTextShapeAnnotation->setShapeFlags(false);
    mpErrorTextShapeAnnotation->applyTransformation();
    addItem(mpErrorTextShapeAnnotation);
  }
}

/*!
 * \brief GraphicsView::removeErrorTextShape
 * Removes the error text shape from the view.
 */
void GraphicsView::removeErrorTextShape()
{
  if (mpErrorTextShapeAnnotation) {
    removeItem(mpErrorTextShapeAnnotation);
    delete mpErrorTextShapeAnnotation;
    mpErrorTextShapeAnnotation = 0;
  }
}

/*!
 * \brief GraphicsView::createConnector
 * Creates a connector while making a connection.\n
 * Ends the connection on the newly created connector.
 */
void GraphicsView::createConnector()
{
  if (mpConnectionLineAnnotation && mpConnectionLineAnnotation->getStartElement()) {
    Element *pConnectorElement = mpConnectionLineAnnotation->getStartElement();
    QString defaultName;
    QString name = getUniqueElementName(pConnectorElement->getClassName(), pConnectorElement->getName(), &defaultName);
    ModelInfo oldModelInfo = mpModelWidget->createModelInfo();
    ModelInstance::Component *pComponent = GraphicsView::createModelInstanceComponent(mpModelWidget->getModelInstance(), name, pConnectorElement->getClassName());
    addElementToView(pComponent, false, true, true, mapToScene(mapFromGlobal(QCursor::pos())), "", true);
    addConnection(mElementsList.last(), true);
    ModelInfo newModelInfo = mpModelWidget->createModelInfo();
    mpModelWidget->getUndoStack()->push(new OMCUndoCommand(mpModelWidget->getLibraryTreeItem(), oldModelInfo, newModelInfo, "Add connector"));
    mpModelWidget->updateModelText();
  }
}

/*!
 * \brief GraphicsView::cancelConnection
 * Cancels the current connecton.
 */
void GraphicsView::cancelConnection()
{
  if (mpConnectionLineAnnotation) {
    removeCurrentConnection();
  }
}

/*!
 * \brief GraphicsView::setInitialState
 * Sets the state as initial.
 */
void GraphicsView::setInitialState()
{
  if (mpTransitionLineAnnotation) {
    QString startComponentName;
    if (mpTransitionLineAnnotation->getStartElement()->getParentElement()) {
      startComponentName = QString("%1.%2").arg(mpTransitionLineAnnotation->getStartElement()->getRootParentElement()->getName())
                           .arg(mpTransitionLineAnnotation->getStartElement()->getName());
    } else {
      startComponentName = mpTransitionLineAnnotation->getStartElement()->getName();
    }
    mpTransitionLineAnnotation->setStartElementName(startComponentName);
    mpTransitionLineAnnotation->setEndElementName("");
    mpTransitionLineAnnotation->setLineType(LineAnnotation::InitialStateType);

    ModelInfo oldModelInfo = mpModelWidget->createModelInfo();
    ModelInstance::InitialState *pInitialState = GraphicsView::createModelInstanceInitialState(mpModelWidget->getModelInstance(), mpTransitionLineAnnotation);
    if (pInitialState) {
      addInitialStateToView(mpTransitionLineAnnotation, false);
      addInitialStateToClass(mpTransitionLineAnnotation);
      ModelInfo newModelInfo = mpModelWidget->createModelInfo();
      mpModelWidget->getUndoStack()->push(new OMCUndoCommand(mpModelWidget->getLibraryTreeItem(), oldModelInfo, newModelInfo, "Add Initial State", true));
      mpModelWidget->updateModelText();
    }
    setIsCreatingTransition(false);
  }
}

/*!
 * \brief GraphicsView::cancelTransition
 * Cancels the current transition.
 */
void GraphicsView::cancelTransition()
{
  if (mpTransitionLineAnnotation) {
    removeCurrentTransition();
  }
}

/*!
 * \brief GraphicsView::getElementsToMoveToNewModel
 * Returns the selected components that createModelFromSelection moves to the new model.
 * Connectors of the current class are not moved since they define its interface.
 * \return
 */
QList<Element*> GraphicsView::getElementsToMoveToNewModel() const
{
  QList<Element*> elements;
  foreach (Element *pElement, mElementsList) {
    if (pElement->isSelected() && !pElement->isInheritedElement() && !pElement->isConnector() && pElement->getModelComponent()) {
      elements.append(pElement);
    }
  }
  return elements;
}

/*!
 * \brief GraphicsView::createModelFromSelection
 * Slot activated when mpCreateModelFromSelectionAction triggered SIGNAL is raised.
 * Asks for the name of the new model and creates it from the selection.
 */
void GraphicsView::createModelFromSelection()
{
  LibraryTreeItem *pLibraryTreeItem = mpModelWidget->getLibraryTreeItem();
  if (!isDiagramView() || !pLibraryTreeItem->isModelica() || pLibraryTreeItem->isSystemLibrary() || mpModelWidget->isElementMode()) {
    return;
  }
  QStringList movedNames;
  foreach (Element *pElement, getElementsToMoveToNewModel()) {
    movedNames.append(pElement->getName());
  }
  if (movedNames.isEmpty()) {
    QMessageBox::information(MainWindow::instance(), QString("%1 - %2").arg(Helper::applicationName, Helper::information),
                             tr("Select at least one component that is not a connector of <b>%1</b>.").arg(pLibraryTreeItem->getName()), QMessageBox::Ok);
    return;
  }
  QStringList usedElementNames;
  foreach (Element *pElement, mElementsList) {
    if (!movedNames.contains(pElement->getName())) {
      usedElementNames.append(pElement->getName());
    }
  }
  foreach (Element *pElement, mInheritedElementsList) {
    usedElementNames.append(pElement->getName());
  }
  QString parentClass;
  if (pLibraryTreeItem->parent() && !pLibraryTreeItem->parent()->isRootItem()) {
    parentClass = pLibraryTreeItem->parent()->getNameStructure();
  }
  CreateModelFromSelectionDialog *pCreateModelFromSelectionDialog = new CreateModelFromSelectionDialog(parentClass, usedElementNames, MainWindow::instance());
  if (pCreateModelFromSelectionDialog->exec() == QDialog::Accepted) {
    createModelFromSelection(pCreateModelFromSelectionDialog->getName(), pCreateModelFromSelectionDialog->getDescription(),
                             pCreateModelFromSelectionDialog->getParentClass(), pCreateModelFromSelectionDialog->getComponentName(),
                             pCreateModelFromSelectionDialog->replaceSelection());
  }
  pCreateModelFromSelectionDialog->deleteLater();
}

/*!
 * \brief GraphicsView::createModelFromSelection
 * Moves the selected components, the connections between them and the selected shapes to a new model.
 * A connector is added to the new model for each connector that is connected to an element outside the selection.
 * The selection is optionally replaced by a component of the new model, connected as the selection was.
 * \param name - the name of the new model.
 * \param description - the description of the new model.
 * \param parentClass - the class to insert the new model in. Empty for the top level.
 * \param componentName - the name of the component that replaces the selection.
 * \param replaceSelection - replace the selection with a component of the new model.
 * \return true on success.
 */
bool GraphicsView::createModelFromSelection(const QString &name, const QString &description, const QString &parentClass, const QString &componentName,
                                            bool replaceSelection)
{
  LibraryTreeItem *pLibraryTreeItem = mpModelWidget->getLibraryTreeItem();
  if (!isDiagramView() || !pLibraryTreeItem->isModelica() || pLibraryTreeItem->isSystemLibrary() || mpModelWidget->isElementMode()
      || name.isEmpty() || (replaceSelection && (componentName.isEmpty() || componentName.compare(name) == 0))) {
    return false;
  }
  const QList<Element*> elements = getElementsToMoveToNewModel();
  if (elements.isEmpty()) {
    return false;
  }
  QStringList movedNames;
  QRectF boundingRect;
  foreach (Element *pElement, elements) {
    movedNames.append(pElement->getName());
    boundingRect = boundingRect.united(pElement->sceneBoundingRect());
  }
  QList<ShapeAnnotation*> shapes;
  foreach (ShapeAnnotation *pShapeAnnotation, mShapesList) {
    if (pShapeAnnotation->isSelected() && !pShapeAnnotation->isInheritedShape()) {
      shapes.append(pShapeAnnotation);
      boundingRect = boundingRect.united(pShapeAnnotation->sceneBoundingRect());
    }
  }

  struct Port {
    QString name;
    QString declaration;
    QString innerName;
    QPointF innerPosition;
    QColor color;
    bool left;
    QPointF diagramPosition;
    QPointF iconPosition;
  };
  struct BoundaryConnection {
    int port;
    QString outerName;
    QPointF outerPosition;
    bool innerIsStart;
    QColor color;
  };
  QList<Port> ports;
  QList<BoundaryConnection> boundaryConnections;
  QStringList connections;
  QStringList usedNames = movedNames;
  foreach (LineAnnotation *pConnection, mConnectionsList) {
    if (pConnection->isInheritedShape() || !pConnection->getStartElement() || !pConnection->getEndElement()) {
      continue;
    }
    const bool startMoved = elements.contains(pConnection->getStartElement()->getRootParentElement());
    const bool endMoved = elements.contains(pConnection->getEndElement()->getRootParentElement());
    if (startMoved && endMoved) {
      connections << "connect(" % pConnection->getStartElementName() % ", " % pConnection->getEndElementName() % ") annotation (" % pConnection->getShapeAnnotation() % ");";
    } else if (startMoved || endMoved) {
      const PointArrayAnnotation &points = pConnection->getPoints();
      if (points.size() < 2) {
        continue;
      }
      BoundaryConnection boundaryConnection;
      boundaryConnection.innerIsStart = startMoved;
      boundaryConnection.color = pConnection->getLineColor();
      Element *pInnerConnector = startMoved ? pConnection->getStartElement() : pConnection->getEndElement();
      const QString innerName = startMoved ? pConnection->getStartElementName() : pConnection->getEndElementName();
      boundaryConnection.outerName = startMoved ? pConnection->getEndElementName() : pConnection->getStartElementName();
      const QPointF innerPosition = pConnection->mapToScene(startMoved ? points.at(0) : points.at(points.size() - 1));
      boundaryConnection.outerPosition = pConnection->mapToScene(startMoved ? points.at(points.size() - 1) : points.at(0));
      // several connections to the same connector share one port
      boundaryConnection.port = -1;
      for (int i = 0; i < ports.size(); ++i) {
        if (ports.at(i).innerName.compare(innerName) == 0) {
          boundaryConnection.port = i;
          break;
        }
      }
      if (boundaryConnection.port < 0) {
        Port port;
        port.innerName = innerName;
        port.innerPosition = innerPosition;
        port.color = boundaryConnection.color;
        port.name = pInnerConnector->getName();
        if (usedNames.contains(port.name)) {
          port.name = QString("%1_%2").arg(pInnerConnector->getRootParentElement()->getName(), pInnerConnector->getName());
        }
        const QString baseName = port.name;
        for (int i = 1; usedNames.contains(port.name); ++i) {
          port.name = QString("%1%2").arg(baseName).arg(i);
        }
        usedNames.append(port.name);
        // a connection to the whole connector array needs an array port
        QString dimensions;
        if (pInnerConnector->isArray() && !innerName.endsWith("]")) {
          const QStringList arrayIndexes = pInnerConnector->getTypedArrayIndexes();
          if (!arrayIndexes.isEmpty()) {
            dimensions = "[" % arrayIndexes.join(", ") % "]";
          }
        }
        port.declaration = pInnerConnector->getClassName() % " " % port.name % dimensions;
        boundaryConnection.port = ports.size();
        ports.append(port);
      }
      boundaryConnections.append(boundaryConnection);
    }
  }

  // The new model is centered at the origin.
  const QPointF center = snapPointToGrid(boundingRect.center());
  const QPointF offset(-qRound(center.x()), -qRound(center.y()));
  QRectF extent = boundingRect.translated(offset).adjusted(-20, -20, 20, 20).united(QRectF(-100, -100, 200, 200));
  extent = QRectF(QPointF(qFloor(extent.left() / 10) * 10, qFloor(extent.top() / 10) * 10),
                  QPointF(qCeil(extent.right() / 10) * 10, qCeil(extent.bottom() / 10) * 10));
  // Place the ports on the left and right border of the diagram at the height of the connector they are connected to.
  QList<int> leftPorts, rightPorts;
  for (int i = 0; i < ports.size(); ++i) {
    Port &port = ports[i];
    const QPointF innerPosition = port.innerPosition + offset;
    port.left = innerPosition.x() <= 0;
    QList<int> &sidePorts = port.left ? leftPorts : rightPorts;
    qreal y = snapPointToGrid(innerPosition).y();
    bool overlaps = true;
    while (overlaps) {
      overlaps = false;
      foreach (int j, sidePorts) {
        if (qAbs(ports.at(j).diagramPosition.y() - y) < 20) {
          y -= 20;
          overlaps = true;
          break;
        }
      }
    }
    extent.setTop(qMin(extent.top(), qFloor((y - 20) / 10) * 10.0));
    port.diagramPosition = QPointF(0, y);
    sidePorts.append(i);
  }
  for (int i = 0; i < ports.size(); ++i) {
    ports[i].diagramPosition.setX(ports.at(i).left ? extent.left() : extent.right());
  }
  // Distribute the ports evenly on the left and right side of the icon, keeping their vertical order from the diagram.
  auto placeIconPorts = [&ports](QList<int> sidePorts, qreal x) {
    std::sort(sidePorts.begin(), sidePorts.end(), [&ports](int a, int b) {return ports.at(a).diagramPosition.y() > ports.at(b).diagramPosition.y();});
    for (int i = 0; i < sidePorts.size(); ++i) {
      ports[sidePorts.at(i)].iconPosition = QPointF(x, qRound((100 - 200 * (i + 0.5) / sidePorts.size()) / 10) * 10);
    }
  };
  placeIconPorts(leftPorts, -110);
  placeIconPorts(rightPorts, 110);

  auto pointString = [](const QPointF &point) {
    return QString("{%1, %2}").arg(point.x()).arg(point.y());
  };
  auto colorString = [](const QColor &color) {
    return QString("{%1, %2, %3}").arg(color.red()).arg(color.green()).arg(color.blue());
  };
  auto linePoints = [&pointString](const QPointF &start, const QPointF &end) -> QString {
    QStringList points;
    points << pointString(start);
    if (start.y() != end.y()) {
      const qreal x = qRound((start.x() + end.x()) / 2);
      points << pointString(QPointF(x, start.y())) << pointString(QPointF(x, end.y()));
    }
    points << pointString(end);
    return "{" % points.join(", ") % "}";
  };
  auto lineString = [&linePoints, &colorString](const QPointF &start, const QPointF &end, const QColor &color) {
    return QString("Line(points=%1, color=%2)").arg(linePoints(start, end), colorString(color));
  };

  // Create the new model.
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  LibraryTreeItem *pParentLibraryTreeItem = pLibraryTreeModel->getRootLibraryTreeItem();
  if (!parentClass.isEmpty()) {
    pParentLibraryTreeItem = pLibraryTreeModel->findLibraryTreeItem(parentClass);
    if (!pParentLibraryTreeItem) {
      return false;
    }
  }
  mpModelWidget->processPendingModelUpdate();
  QString classText = "model " % name;
  if (!description.isEmpty()) {
    classText += " \"" % StringHandler::escapeString(description) % "\"";
  }
  classText += " end " % name % ";";
  QString fileName = name;
  if (!pParentLibraryTreeItem->isRootItem()) {
    classText = "within " % pParentLibraryTreeItem->getNameStructure() % "; " % classText;
    fileName = pParentLibraryTreeItem->isSaveInOneFile() ? pParentLibraryTreeItem->mClassInformation.fileName : pParentLibraryTreeItem->getNameStructure() % "." % name;
  }
  const QString newClassName = pParentLibraryTreeItem->isRootItem() ? name : pParentLibraryTreeItem->getNameStructure() % "." % name;
  if (!pOMCProxy->loadString(classText, fileName, Helper::utf8, false, false)) {
    QMessageBox::critical(MainWindow::instance(), QString("%1 - %2").arg(Helper::applicationName, Helper::error),
                          GUIMessages::getMessage(GUIMessages::ERROR_OCCURRED).arg(pOMCProxy->getErrorString()), QMessageBox::Ok);
    return false;
  }
  QStringList movedItems;
  foreach (Element *pElement, elements) {
    movedItems << pElement->getModelComponent()->toString(false, true) % " annotation(" % pElement->getPlacementAnnotation(true) % ");";
  }
  if (!connections.isEmpty()) {
    movedItems << "equation" << connections;
  }
  if (!shapes.isEmpty()) {
    QStringList graphics;
    foreach (ShapeAnnotation *pShapeAnnotation, shapes) {
      graphics << pShapeAnnotation->getShapeAnnotation();
    }
    movedItems << "annotation (Diagram(graphics={" % graphics.join(", ") % "}));";
  }
  pOMCProxy->loadClassContentString(movedItems.join("\n"), newClassName, qRound(offset.x()), qRound(offset.y()));
  QStringList portItems, portConnections;
  foreach (const Port &port, ports) {
    portItems << port.declaration % " annotation(Placement(transformation(origin=" % pointString(port.diagramPosition) % ", extent={{-10, -10}, {10, 10}}), "
                 % "iconTransformation(origin=" % pointString(port.iconPosition) % ", extent={{-10, -10}, {10, 10}})));";
    portConnections << "connect(" % port.name % ", " % port.innerName % ") annotation ("
                       % lineString(port.diagramPosition, port.innerPosition + offset, port.color) % ");";
  }
  if (!portConnections.isEmpty()) {
    portItems << "equation" << portConnections;
  }
  /* A new top level class uses the same libraries as the top level class of the model it is created from,
   * and that top level class if the model is in a package that has a version.
   */
  QString usesAnnotation;
  if (pParentLibraryTreeItem->isRootItem()) {
    const QString topLevelClassName = StringHandler::getFirstWordBeforeDot(pLibraryTreeItem->getNameStructure());
    QStringList uses;
    bool topLevelClassInUses = false;
    foreach (const QList<QString> &library, pOMCProxy->getUses(topLevelClassName)) {
      if (library.size() > 1) {
        uses.append(QString("%1(version=\"%2\")").arg(library.at(0), library.at(1)));
        topLevelClassInUses = topLevelClassInUses || library.at(0).compare(topLevelClassName) == 0;
      }
    }
    LibraryTreeItem *pTopLevelLibraryTreeItem = pLibraryTreeModel->findLibraryTreeItem(topLevelClassName);
    if (pTopLevelLibraryTreeItem && pTopLevelLibraryTreeItem != pLibraryTreeItem && !topLevelClassInUses
        && !pTopLevelLibraryTreeItem->mClassInformation.version.isEmpty()) {
      uses.append(QString("%1(version=\"%2\")").arg(topLevelClassName, pTopLevelLibraryTreeItem->mClassInformation.version));
    }
    if (!uses.isEmpty()) {
      usesAnnotation = ", uses(" % uses.join(", ") % ")";
    }
  }
  portItems << QString("annotation (Icon(graphics={Rectangle(extent={{-100, 100}, {100, -100}}, lineColor={0, 0, 127}, fillColor={255, 255, 255}, "
                       "fillPattern=FillPattern.Solid), Text(extent={{-150, 150}, {150, 110}}, textString=\"%name\", textColor={0, 0, 255})}), "
                       "Diagram(coordinateSystem(extent={%1, %2}))%3);").arg(pointString(extent.topLeft()), pointString(extent.bottomRight()), usesAnnotation);
  pOMCProxy->loadClassContentString(portItems.join("\n"), newClassName);
  // Add the new model to the Libraries Browser.
  LibraryTreeItem *pNewLibraryTreeItem = pLibraryTreeModel->createLibraryTreeItem(name, pParentLibraryTreeItem, false, false, true);
  pNewLibraryTreeItem->setSaveContentsType(LibraryTreeItem::SaveInOneFile);
  if (pParentLibraryTreeItem->isSaveFolderStructure()) {
    pParentLibraryTreeItem->setIsSaved(false);
    pLibraryTreeModel->updateLibraryTreeItem(pParentLibraryTreeItem);
  }
  pLibraryTreeModel->updateLibraryTreeItemClassText(pNewLibraryTreeItem);

  if (!replaceSelection) {
    pLibraryTreeModel->showModelWidget(pNewLibraryTreeItem, true);
    return true;
  }
  // Replace the selection with a component of the new model.
  const QString action = "Create new model from selection";
  mpModelWidget->beginMacro(action);
  clearSelection();
  foreach (Element *pElement, elements) {
    pElement->setSelected(true);
  }
  foreach (ShapeAnnotation *pShapeAnnotation, shapes) {
    pShapeAnnotation->setSelected(true);
  }
  deleteItems();
  mpModelWidget->processPendingModelUpdate();
  ModelInfo oldModelInfo = mpModelWidget->createModelInfo();
  QStringList componentItems;
  componentItems << newClassName % " " % componentName % " annotation(Placement(transformation(origin=" % pointString(center) % ", extent={{-10, -10}, {10, 10}})));";
  if (!boundaryConnections.isEmpty()) {
    componentItems << "equation";
  }
  struct NewConnection {
    QString from;
    QString to;
    QString points;
    QColor color;
  };
  QList<NewConnection> newConnections;
  foreach (const BoundaryConnection &boundaryConnection, boundaryConnections) {
    const Port &port = ports.at(boundaryConnection.port);
    const QString portName = componentName % "." % port.name;
    // the icon of the component is scaled from {{-100, -100}, {100, 100}} to {{-10, -10}, {10, 10}}
    const QPointF portPosition = center + port.iconPosition / 10;
    NewConnection newConnection;
    if (boundaryConnection.innerIsStart) {
      newConnection = {portName, boundaryConnection.outerName, linePoints(portPosition, boundaryConnection.outerPosition), boundaryConnection.color};
    } else {
      newConnection = {boundaryConnection.outerName, portName, linePoints(boundaryConnection.outerPosition, portPosition), boundaryConnection.color};
    }
    componentItems << "connect(" % newConnection.from % ", " % newConnection.to % ") annotation (Line(points=" % newConnection.points
                      % ", color=" % colorString(newConnection.color) % "));";
    newConnections.append(newConnection);
  }
  if (!pOMCProxy->loadClassContentString(componentItems.join("\n"), pLibraryTreeItem->getNameStructure())) {
    mpModelWidget->endMacro();
    return false;
  }
  /* Add the new component and connections to the view before creating the ModelInfo.
   * OMCUndoCommand redraws the model by matching the elements and connections of the ModelInfo by position.
   */
  ModelInstance::Component *pComponent = GraphicsView::createModelInstanceComponent(mpModelWidget->getModelInstance(), componentName, newClassName, false);
  addElementToView(pComponent, false, false, false, QPointF(0, 0), QString("Placement(true,%1,%2,-10,-10,10,10,0,-,-,-,-,-,-,)").arg(center.x()).arg(center.y()), false);
  foreach (const NewConnection &newConnection, newConnections) {
    const QString lineShape = QString("true, {0, 0}, 0, %1, %2, LinePattern.Solid, 0.25, {Arrow.None, Arrow.None}, 3, Smooth.None")
                              .arg(newConnection.points, colorString(newConnection.color));
    LineAnnotation *pConnectionLineAnnotation = new LineAnnotation(lineShape, 0, 0, this);
    pConnectionLineAnnotation->setStartElementName(newConnection.from);
    pConnectionLineAnnotation->setEndElementName(newConnection.to);
    addConnectionToView(pConnectionLineAnnotation, false);
  }
  ModelInfo newModelInfo = mpModelWidget->createModelInfo();
  mpModelWidget->getUndoStack()->push(new OMCUndoCommand(pLibraryTreeItem, oldModelInfo, newModelInfo, action));
  mpModelWidget->updateModelText();
  mpModelWidget->endMacro();
  return true;
}

/*!
 * \brief GraphicsView::dragMoveEvent
 * Defines what happens when dragged and moved an object in a GraphicsView.
 * \param event - contains information of the drag operation.
 */
void GraphicsView::dragMoveEvent(QDragMoveEvent *event)
{
  // check if the class is system library or a package or a OMSimulator model
  if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView() ||
      mpModelWidget->getLibraryTreeItem()->getRestriction() == StringHandler::Package ||
      mpModelWidget->getLibraryTreeItem()->isSSP()) {
    event->ignore();
    return;
  }
  // read the mime data from the event
  if (event->mimeData()->hasFormat(Helper::modelicaComponentFormat) || event->mimeData()->hasFormat(Helper::modelicaFileFormat)) {
    event->setDropAction(Qt::CopyAction);
    event->accept();
  } else {
    event->ignore();
  }
}

/*!
 * \brief GraphicsView::dropEvent
 * Defines what happens when an object is dropped in a GraphicsView.
 * \param event - contains information of the drop operation.
 */
void GraphicsView::dropEvent(QDropEvent *event)
{
  setFocus();
  MainWindow *pMainWindow = MainWindow::instance();
  // check mimeData
  if (!event->mimeData()->hasFormat(Helper::modelicaComponentFormat) && !event->mimeData()->hasFormat(Helper::modelicaFileFormat)) {
    event->ignore();
    return;
  } else if (event->mimeData()->hasFormat(Helper::modelicaFileFormat)) {
    pMainWindow->openDroppedFile(event->mimeData());
    event->accept();
  } else if (event->mimeData()->hasFormat(Helper::modelicaComponentFormat)) {
    // check if the class is system library
    if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) {
      event->ignore();
      return;
    }
    QByteArray itemData = event->mimeData()->data(Helper::modelicaComponentFormat);
    QDataStream dataStream(&itemData, QIODevice::ReadOnly);
    QString className;
    dataStream >> className;
    if (addComponent(className, mapToScene(event->position().toPoint()))) {
      event->accept();
    } else {
      event->ignore();
    }
  } else {
    event->ignore();
  }
}

void GraphicsView::drawBackground(QPainter *painter, const QRectF &rect)
{
  if (mSkipBackground) {
    return;
  }
  QPen grayPen(QBrush(QColor(192, 192, 192)), 0);
  QPen lightGrayPen(QBrush(QColor(229, 229, 229)), 0);
  if (mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView()) {
    painter->setBrush(QBrush(Style::readOnlyViewBackgroundColor(), Qt::SolidPattern));
  } else if (isIconView()) {
    painter->setBrush(QBrush(Style::iconViewBackgroundColor(), Qt::SolidPattern));
  } else {
    painter->setBrush(QBrush(Style::diagramViewBackgroundColor(), Qt::SolidPattern));
  }
  // draw scene rectangle white background
  painter->setPen(Qt::NoPen);
  painter->drawRect(rect);
  painter->setBrush(QBrush(Qt::white, Qt::SolidPattern));
  QRectF extentRectangle = mMergedCoordinateSystem.getExtentRectangle();
  painter->drawRect(extentRectangle);
  if (mpModelWidget->getModelWidgetContainer()->isShowGridLines()
      && !(mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView())) {
    painter->setBrush(Qt::NoBrush);
    painter->setPen(lightGrayPen);
    /* Draw left half vertical lines */
    int horizontalGridStep = mMergedCoordinateSystem.getHorizontalGridStep() * 10;
    qreal xAxisStep = 0;
    qreal yAxisStep = rect.y();
    xAxisStep -= horizontalGridStep;
    while (xAxisStep > rect.left()) {
      painter->drawLine(QPointF(xAxisStep, yAxisStep), QPointF(xAxisStep, rect.bottom()));
      xAxisStep -= horizontalGridStep;
    }
    /* Draw right half vertical lines */
    xAxisStep = 0;
    while (xAxisStep < rect.right()) {
      painter->drawLine(QPointF(xAxisStep, yAxisStep), QPointF(xAxisStep, rect.bottom()));
      xAxisStep += horizontalGridStep;
    }
    /* Draw left half horizontal lines */
    int verticalGridStep = mMergedCoordinateSystem.getVerticalGridStep() * 10;
    xAxisStep = rect.x();
    yAxisStep = 0;
    yAxisStep += verticalGridStep;
    while (yAxisStep < rect.bottom()) {
      painter->drawLine(QPointF(xAxisStep, yAxisStep), QPointF(rect.right(), yAxisStep));
      yAxisStep += verticalGridStep;
    }
    /* Draw right half horizontal lines */
    yAxisStep = 0;
    while (yAxisStep > rect.top()) {
      painter->drawLine(QPointF(xAxisStep, yAxisStep), QPointF(rect.right(), yAxisStep));
      yAxisStep -= verticalGridStep;
    }
    /* Draw horizontal and vertical gray line from 0,0 */
    painter->setPen(grayPen);
    painter->drawLine(QPointF(rect.left(), 0), QPointF(rect.right(), 0));
    painter->drawLine(QPointF(0, rect.top()), QPointF(0, rect.bottom()));
  }
  // draw scene rectangle
  painter->setPen(grayPen);
  painter->drawRect(extentRectangle);
}

//! Defines what happens when clicking in a GraphicsView.
//! @param event contains information of the mouse click operation.
void GraphicsView::mousePressEvent(QMouseEvent *event)
{
  if (event->button() == Qt::RightButton) {
    return;
  }
  // if user is starting panning with middle mouse button or Ctrl+left click.
  if (event->button() == Qt::MiddleButton || QApplication::keyboardModifiers() == Qt::ControlModifier) {
    setIsPanning(true);
    mLastMouseEventPos = event->pos();
    QGraphicsView::mousePressEvent(event);
    return;
  }
  MainWindow *pMainWindow = MainWindow::instance();
  QPointF scenePos = mapToScene(event->pos());
  QPointF snappedPoint = snapPointToGrid(scenePos);
  bool eventConsumed = false;
  // if left button presses and we are creating a connector
  if (isCreatingConnection()) {
    if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
      mpConnectionLineAnnotation->addPoint(roundPoint(scenePos));
    } else {
      mpConnectionLineAnnotation->addPoint(snappedPoint);
    }
    eventConsumed = true;
  } else if (isCreatingTransition()) {
    mpTransitionLineAnnotation->addPoint(snappedPoint);
    eventConsumed = true;
  } else if (pMainWindow->getLineShapeAction()->isChecked()) {
    /* if line shape tool button is checked then create a line */
    createLineShape(snappedPoint);
    eventConsumed = true;
  } else if (pMainWindow->getPolygonShapeAction()->isChecked()) {
    /* if polygon shape tool button is checked then create a polygon */
    createPolygonShape(snappedPoint);
    eventConsumed = true;
  } else if (pMainWindow->getRectangleShapeAction()->isChecked()) {
    /* if rectangle shape tool button is checked then create a rectangle */
    createRectangleShape(snappedPoint);
    eventConsumed = true;
  } else if (pMainWindow->getEllipseShapeAction()->isChecked()) {
    /* if ellipse shape tool button is checked then create an ellipse */
    createEllipseShape(snappedPoint);
    eventConsumed = true;
  } else if (pMainWindow->getTextShapeAction()->isChecked()) {
    /* if text shape tool button is checked then create a text */
    createTextShape(snappedPoint);
    eventConsumed = true;
  } else if (pMainWindow->getBitmapShapeAction()->isChecked()) {
    /* if bitmap shape tool button is checked then create a bitmap */
    createBitmapShape(snappedPoint);
    eventConsumed = true;
  } else if (dynamic_cast<ResizerItem*>(itemAt(event->pos()))) {
    // do nothing if resizer item is clicked. It will be handled in its class mousePressEvent();
  } else if (dynamic_cast<CornerItem*>(itemAt(event->pos()))) {
    // do nothing if corner item is clicked. It will be handled in its class mousePressEvent();
  } else {
    // this flag is just used to have separate identity for if statement in mouse release event of graphicsview
    setIsMovingComponentsAndShapes(true);
    // save the position of all components
    foreach (Element *pElement, mElementsList) {
      pElement->setOldPosition(pElement->pos());
      pElement->setOldScenePosition(pElement->scenePos());
    }
    // save the position of all shapes
    foreach (ShapeAnnotation *pShapeAnnotation, mShapesList) {
      pShapeAnnotation->setOldScenePosition(pShapeAnnotation->scenePos());
    }
    // save annotations of all connections
    foreach (LineAnnotation *pConnectionLineAnnotation, mConnectionsList) {
      pConnectionLineAnnotation->setOldAnnotation(pConnectionLineAnnotation->getOMCShapeAnnotation());
    }
    // save annotations of all transitions
    foreach (LineAnnotation *pTransitionLineAnnotation, mTransitionsList) {
      pTransitionLineAnnotation->setOldAnnotation(pTransitionLineAnnotation->getOMCShapeAnnotation());
    }
    // save annotations of all initial states
    foreach (LineAnnotation *pInitialStateLineAnnotation, mInitialStatesList) {
      pInitialStateLineAnnotation->setOldAnnotation(pInitialStateLineAnnotation->getOMCShapeAnnotation());
    }
  }
  // if connector is clicked
  if (Element *pComponent = connectorElementAtPosition(event->pos())) {
    if (!isCreatingConnection()) {
      mpClickedComponent = pComponent;
    } else if (isCreatingConnection()) {
      addConnection(pComponent);  // end the connection
      eventConsumed = true; // consume the event so that connection line or end component will not become selected
    }
  } else if (Element *pComponent = stateElementAtPosition(event->pos())) { // if state is clicked
    if (!isCreatingTransition()) {
      mpClickedState = pComponent;
    } else if (isCreatingTransition()) {
      addTransition(pComponent);  // end the transition
      eventConsumed = true; // consume the event so that transition line or end component will not become selected
    }
  }
  if (!eventConsumed) {
    /* Ticket:4379 Select multiple objects with [Shift] key (not with [Control] key)
     * To provide multi select we switch the shift key with control.
     */
    if (event->modifiers() & Qt::ShiftModifier) {
      event->setModifiers((event->modifiers() & ~Qt::ShiftModifier) | Qt::ControlModifier);
    }
    QGraphicsView::mousePressEvent(event);
  }
  setFocus(Qt::ActiveWindowFocusReason);
}

/*!
 * \brief GraphicsView::mouseMoveEvent
 * Defines what happens when the mouse is moving in a GraphicsView.
 * \param event contains information of the mouse moving operation.
 */
void GraphicsView::mouseMoveEvent(QMouseEvent *event)
{
  // if we are in panning mode
  if (isPanning()) {
    QScrollBar *pHorizontalScrollBar = horizontalScrollBar();
    QScrollBar *pVerticalScrollBar = verticalScrollBar();
    QPoint delta = event->pos() - mLastMouseEventPos;
    mLastMouseEventPos = event->pos();
    pHorizontalScrollBar->setValue(pHorizontalScrollBar->value() + (isRightToLeft() ? delta.x() : -delta.x()));
    pVerticalScrollBar->setValue(pVerticalScrollBar->value() - delta.y());
    QGraphicsView::mouseMoveEvent(event);
    return;
  }
  mLastMouseScenePosition = mapToScene(event->pos()).toPoint();
  mHasLastMouseScenePosition = true;
  QPointF snappedPoint = snapPointToGrid(mapToScene(event->pos()));
  // if user mouse over connector show Qt::CrossCursor.
  bool setCrossCursor = false;
  if (connectorElementAtPosition(event->pos()) || stateElementAtPosition(event->pos())) {
    setCrossCursor = true;
    /* If setOverrideCursor() has been called twice, calling restoreOverrideCursor() will activate the first cursor set.
   * Calling this function a second time restores the original widgets' cursors.
   * So we only set the cursor if it is not already Qt::CrossCursor.
   */
    if (!QApplication::overrideCursor() || QApplication::overrideCursor()->shape() != Qt::CrossCursor) {
      QApplication::setOverrideCursor(Qt::CrossCursor);
    }
  }
  // if user mouse is not on connector then reset the cursor.
  if (!setCrossCursor && QApplication::overrideCursor()) {
    QApplication::restoreOverrideCursor();
  }
  //If creating connector, the end port shall be updated to the mouse position.
  if (isCreatingConnection()) {
    if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
      mpConnectionLineAnnotation->updateEndPoint(roundPoint(mapToScene(event->pos())));
    } else {
      mpConnectionLineAnnotation->updateEndPoint(snappedPoint);
    }
  } else if (isCreatingTransition()) {
    mpTransitionLineAnnotation->updateEndPoint(snappedPoint);
  } else if (isCreatingLineShape()) {
    mpLineShapeAnnotation->updateEndPoint(snappedPoint);
  } else if (isCreatingPolygonShape()) {
    mpPolygonShapeAnnotation->updateEndPoint(snappedPoint);
  } else if (isCreatingRectangleShape()) {
    mpRectangleShapeAnnotation->updateExtent(1, snappedPoint);
  } else if (isCreatingEllipseShape()) {
    mpEllipseShapeAnnotation->updateExtent(1, snappedPoint);
  } else if (isCreatingTextShape()) {
    mpTextShapeAnnotation->updateExtent(1, snappedPoint);
  } else if (isCreatingBitmapShape()) {
    mpBitmapShapeAnnotation->updateExtent(1, snappedPoint);
  } else if (mpClickedComponent) {
    addConnection(mpClickedComponent);  // start the connection
    if (mpClickedComponent) { // if we creating a connection then don't select the starting component.
      mpClickedComponent->setSelected(false);
    }
  } else if (mpClickedState) {
    addTransition(mpClickedState);  // start the transition
    if (mpClickedState) { // if we creating a transition then don't select the starting state.
      mpClickedState->setSelected(false);
    }
  }
  QGraphicsView::mouseMoveEvent(event);
  // after the base class has moved the dragged items
  updatePositionLabel();
}

void GraphicsView::mouseReleaseEvent(QMouseEvent *event)
{
  if (event->button() == Qt::RightButton) {
    return;
  }
  setIsPanning(false);
  mpClickedComponent = 0;
  mpClickedState = 0;

  if (isMovingComponentsAndShapes()) {
    setIsMovingComponentsAndShapes(false);
    bool hasComponentMoved = false;
    bool hasShapeMoved = false;
    bool beginMacro = false;
    // if component position is really changed then update element annotation
    foreach (Element *pElement, mElementsList) {
      if (pElement->getOldPosition() != pElement->pos()) {
        if (!beginMacro) {
          mpModelWidget->beginMacro("Move items by mouse");
          beginMacro = true;
        }
        Transformation oldTransformation = pElement->mTransformation;
        QPointF positionDifference = pElement->scenePos() - pElement->getOldScenePosition();
        pElement->mTransformation.adjustPosition(positionDifference.x(), positionDifference.y());
        pElement->updateElementTransformations(oldTransformation, true);
        hasComponentMoved = true;
      }
    }
    // if shape position is changed then update class annotation
    foreach (ShapeAnnotation *pShapeAnnotation, mShapesList) {
      if (pShapeAnnotation->getOldScenePosition() != pShapeAnnotation->scenePos()) {
        if (!beginMacro) {
          mpModelWidget->beginMacro("Move items by mouse");
          beginMacro = true;
        }
        QPointF positionDifference = pShapeAnnotation->scenePos() - pShapeAnnotation->getOldScenePosition();
        pShapeAnnotation->moveShape(positionDifference.x(), positionDifference.y());
        hasShapeMoved = true;
      }
    }
    if (hasShapeMoved) {
      addClassAnnotation();
    }
    if (hasComponentMoved || hasShapeMoved) {
      mpModelWidget->updateModelText();
    }
    // if we have started he undo stack macro then we should end it.
    if (beginMacro) {
      mpModelWidget->endMacro();
    }
  }
  /* Ticket:4379 Select multiple objects with [Shift] key (not with [Control] key)
   * To provide multi select we switch the shift key with control.
   * Yes we need to do this in both mousePressEvent and mouseReleaseEvent.
   */
  if (event->modifiers() & Qt::ShiftModifier) {
    event->setModifiers((event->modifiers() & ~Qt::ShiftModifier) | Qt::ControlModifier);
  }
  QGraphicsView::mouseReleaseEvent(event);
}

bool GraphicsView::handleDoubleClickOnComponent(QMouseEvent *event)
{
  bool shouldEnactQTDoubleClick = true;
  Element *pComponent = elementAtPosition(event->pos());
  if (pComponent) {
    shouldEnactQTDoubleClick = false;
    Element *pRootComponent = pComponent->getRootParentElement();
    if (pRootComponent) {
      removeCurrentConnection();
      if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
        pRootComponent->handleOMSElementDoubleClick();
      } else {
        removeCurrentTransition();
        bool shiftModifier = QApplication::keyboardModifiers().testFlag(Qt::ShiftModifier);
        bool controlModifier = QApplication::keyboardModifiers().testFlag(Qt::ControlModifier);
        /* ticket:4401 Open component class with shift + double click */
        if (!controlModifier && shiftModifier) {
          pRootComponent->openClass();
        } else if (controlModifier && !shiftModifier) {
          pRootComponent->showElement();
        } else {
          pRootComponent->showParameters();
        }
      }
    }
  }
  return shouldEnactQTDoubleClick;
}

/*!
 * \brief GraphicsView::mouseDoubleClickEvent
 * Defines what happens when double clicking in a GraphicsView.
 * \param event
 */
void GraphicsView::mouseDoubleClickEvent(QMouseEvent *event)
{
  /* If is visualization view.
   * Issue #12049. Stop double click event when the getModelInstance API fails.
   */
  if (isVisualizationView() || (mpModelWidget->getLibraryTreeItem()->isModelica() && mpModelWidget->getModelInstance()->isModelJsonEmpty())) {
    return;
  }
  /* Only handle the double click event for the left mouse button. */
  if (event->button() != Qt::LeftButton) {
    QGraphicsView::mouseDoubleClickEvent(event);
    return;
  }
  const bool removeLastAddedPoint = true;
  // if double clicking on an empty space, show a searchable quick insert menu.
  if (!itemAt(event->pos())) {
    if (mpModelWidget->getLibraryTreeItem()->isModelica() && !mpModelWidget->getLibraryTreeItem()->isSystemLibrary()) {
      LibraryTreeModel *treeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
      QuickInsertWidget *menu = new QuickInsertWidget(treeModel, this);

      QString selectedClass;

      QEventLoop loop;
      connect(menu, &QuickInsertWidget::classSelected, [&](const QString &className) {
          selectedClass = className;
          loop.quit();
      });
      connect(menu, &QuickInsertWidget::destroyed, &loop, &QEventLoop::quit);

      menu->showAt(event->globalPosition().toPoint());
      loop.exec(); // blocking until loop.quit() call

      if (!selectedClass.isEmpty()) {
          addComponent(selectedClass, mapToScene(event->pos()));
      }
      return;
    }
  }
  if (isCreatingLineShape()) {
    finishDrawingLineShape(removeLastAddedPoint);
    setFocus(Qt::ActiveWindowFocusReason);
    return;
  } else if (isCreatingPolygonShape()) {
    finishDrawingPolygonShape(removeLastAddedPoint);
    setFocus(Qt::ActiveWindowFocusReason);
    return;
  }
  ShapeAnnotation *pShapeAnnotation = dynamic_cast<ShapeAnnotation*>(itemAt(event->pos()));
  /* Double click on Component also end up here.
   * But we don't have GraphicsView for the shapes inside the Component so we can go out of this block.
   */
  if (!isCreatingConnection() && !isCreatingTransition() && pShapeAnnotation && pShapeAnnotation->getGraphicsView()) {
    LineAnnotation *pTransitionLineAnnotation = dynamic_cast<LineAnnotation*>(pShapeAnnotation);
    if (pTransitionLineAnnotation && pTransitionLineAnnotation->isTransition()) {
      pShapeAnnotation->editTransition();
    } else {
      pShapeAnnotation->showShapeProperties();
    }
    return;
  }
  if (!handleDoubleClickOnComponent(event)) {
    return;
  }
  QGraphicsView::mouseDoubleClickEvent(event);
}

/*!
 * \brief GraphicsView::focusOutEvent
 * \param event
 */
void GraphicsView::focusOutEvent(QFocusEvent *event)
{
  // makesure we reset the Qt::CrossCursor
  if (QApplication::overrideCursor() && QApplication::overrideCursor()->shape() == Qt::CrossCursor) {
    QApplication::restoreOverrideCursor();
  }
  /*If we get a focus out event while drawing. Stop drawing.*/
  if (isCreatingShape()) {
    finishDrawingGenericShape();
  }
  QGraphicsView::focusOutEvent(event);
}

void GraphicsView::keyPressEvent(QKeyEvent *event)
{
  // save annotations of all connections
  foreach (LineAnnotation *pConnectionLineAnnotation, mConnectionsList) {
    pConnectionLineAnnotation->setOldAnnotation(pConnectionLineAnnotation->getOMCShapeAnnotation());
  }
  // save annotations of all transitions
  foreach (LineAnnotation *pTransitionLineAnnotation, mTransitionsList) {
    pTransitionLineAnnotation->setOldAnnotation(pTransitionLineAnnotation->getOMCShapeAnnotation());
  }
  // save annotations of all initial states
  foreach (LineAnnotation *pInitialStateLineAnnotation, mInitialStatesList) {
    pInitialStateLineAnnotation->setOldAnnotation(pInitialStateLineAnnotation->getOMCShapeAnnotation());
  }
  bool shiftModifier = event->modifiers().testFlag(Qt::ShiftModifier);
  bool controlModifier = event->modifiers().testFlag(Qt::ControlModifier);
  if (event->key() == Qt::Key_Delete && isAnyItemSelectedAndEditable(event->key())) {
    deleteItems();
  } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_Up && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move up by key press");
    emit keyPressUp();
    mpModelWidget->endMacro();
  } else if (shiftModifier && !controlModifier && event->key() == Qt::Key_Up && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move shift up by key press");
    emit keyPressShiftUp();
    mpModelWidget->endMacro();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_Up && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move control up by key press");
    emit keyPressCtrlUp();
    mpModelWidget->endMacro();
  } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_Down && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move down by key press");
    emit keyPressDown();
    mpModelWidget->endMacro();
  } else if (shiftModifier && !controlModifier && event->key() == Qt::Key_Down && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move shift down by key press");
    emit keyPressShiftDown();
    mpModelWidget->endMacro();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_Down && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move control down by key press");
    emit keyPressCtrlDown();
    mpModelWidget->endMacro();
  } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_Left && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move left by key press");
    emit keyPressLeft();
    mpModelWidget->endMacro();
  } else if (shiftModifier && !controlModifier && event->key() == Qt::Key_Left && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move shift left by key press");
    emit keyPressShiftLeft();
    mpModelWidget->endMacro();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_Left && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move control left by key press");
    emit keyPressCtrlLeft();
    mpModelWidget->endMacro();
  } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_Right && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move right by key press");
    emit keyPressRight();
    mpModelWidget->endMacro();
  } else if (shiftModifier && !controlModifier && event->key() == Qt::Key_Right && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move shift right by key press");
    emit keyPressShiftRight();
    mpModelWidget->endMacro();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_Right && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Move control right by key press");
    emit keyPressCtrlRight();
    mpModelWidget->endMacro();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_A) {
    selectAll();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_X && isAnyItemSelectedAndEditable(event->key()) && mpModelWidget->getLibraryTreeItem()->isModelica()) {
    cutItems();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_C && mpModelWidget->getLibraryTreeItem()->isModelica()) {
    copyItems();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_V && mpModelWidget->getLibraryTreeItem()->isModelica()) {
    bool isSystemLibrary = mpModelWidget->getLibraryTreeItem()->isSystemLibrary() || mpModelWidget->isElementMode() || isVisualizationView();
    if (!isSystemLibrary) {
      pasteItems();
    }
  } else if (controlModifier && event->key() == Qt::Key_D && isAnyItemSelectedAndEditable(event->key())) {
    duplicateItems("Duplicate by key press");
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_R && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Rotate clockwise by key press");
    emit keyPressRotateClockwise();
    mpModelWidget->endMacro();
  } else if (shiftModifier && controlModifier && event->key() == Qt::Key_R && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Rotate anti clockwise by key press");
    emit keyPressRotateAntiClockwise();
    mpModelWidget->endMacro();
  } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_H && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Flip horizontal by key press");
    emit keyPressFlipHorizontal();
    mpModelWidget->endMacro();
  } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_V && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->beginMacro("Flip vertical by key press");
    emit keyPressFlipVertical();
    mpModelWidget->endMacro();
  } else if (shiftModifier && !controlModifier && (event->key() == Qt::Key_Enter || event->key() == Qt::Key_Return)) {
    /* ticket:4401 Open component class with shift + Enter */
    QList<QGraphicsItem*> selectedItems = scene()->selectedItems();
    if (selectedItems.size() == 1) {
      Element *pComponent = dynamic_cast<Element*>(selectedItems.at(0));
      if (pComponent) {
        Element *pRootComponent = pComponent->getRootParentElement();
        if (pRootComponent) {
          pRootComponent->openClass();
        }
      }
    }
  } else if (event->key() == Qt::Key_Escape && isCreatingConnection()) {
    removeCurrentConnection();
  } else if (event->key() == Qt::Key_Escape && isCreatingTransition()) {
    removeCurrentTransition();
  } else if (event->key() == Qt::Key_Escape && isCreatingShape()) {
    finishDrawingGenericShape();
  } else {
    QGraphicsView::keyPressEvent(event);
  }
}

void GraphicsView::uncheckAllShapeDrawingActions()
{
  MainWindow *pMainWindow = MainWindow::instance();
  pMainWindow->toggleShapesButton();
}

//! Defines what shall happen when a key is released.
//! @param event contains information about the keypress operation.
void GraphicsView::keyReleaseEvent(QKeyEvent *event)
{
  /* if user has pressed and hold the key. */
  if (event->isAutoRepeat()) {
    return QGraphicsView::keyReleaseEvent(event);
  }
  bool shiftModifier = event->modifiers().testFlag(Qt::ShiftModifier);
  bool controlModifier = event->modifiers().testFlag(Qt::ControlModifier);
  /* handle keys */
  if (!shiftModifier && !controlModifier && event->key() == Qt::Key_Up && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (shiftModifier && !controlModifier && event->key() == Qt::Key_Up && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_Up && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_Down && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (shiftModifier && !controlModifier && event->key() == Qt::Key_Down && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_Down && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_Left && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (shiftModifier && !controlModifier && event->key() == Qt::Key_Left && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_Left && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_Right && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (shiftModifier && !controlModifier && event->key() == Qt::Key_Right && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_Right && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (controlModifier && event->key() == Qt::Key_D && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (!shiftModifier && controlModifier && event->key() == Qt::Key_R && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (shiftModifier && controlModifier && event->key() == Qt::Key_R && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_H && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else if (!shiftModifier && !controlModifier && event->key() == Qt::Key_V && isAnyItemSelectedAndEditable(event->key())) {
    mpModelWidget->updateClassAnnotationIfNeeded();
    mpModelWidget->updateModelText();
  } else {
    QGraphicsView::keyReleaseEvent(event);
  }
}

/*!
 * \brief GraphicsView::contextMenuEvent
 * Shows the context menu.
 * \param event
 */
void GraphicsView::contextMenuEvent(QContextMenuEvent *event)
{
  /* If we are creating the connection OR creating any shape OR is visualization view then don't show context menu
   * Issue #12049. Stop context menu event when the getModelInstance API fails.
   */
  if (isCreatingShape() || isVisualizationView() || (mpModelWidget->getLibraryTreeItem()->isModelica() && mpModelWidget->getModelInstance()->isModelJsonEmpty())) {
    return;
  }

  /* Helper to execute a context menu and update the connection end point if the
   * menu is dismissed without selecting an action.
   */
  auto execContextMenu = [this](QMenu &menu, const QPoint &globalPos) {
    QAction *pAction = menu.exec(globalPos);
    /* Null pAction is returned if user dismisses the context menu.
     * Update the connection end point accordingly in that case.
     * See issue #16157.
     */
    if (!pAction && mpConnectionLineAnnotation) {
      QPoint viewPos = viewport()->mapFromGlobal(QCursor::pos());
      QPointF scenePos = snapPointToGrid(mapToScene(viewPos));
      mpConnectionLineAnnotation->updateEndPoint(scenePos);
    }
  };

  // if creating a connection
  if (isCreatingConnection()) {
    if (mpModelWidget->getLibraryTreeItem()->isModelica()) {
      QMenu menu(MainWindow::instance());
      menu.addAction(mpCreateConnectorAction);
      menu.addSeparator();
      menu.addAction(mpCancelConnectionAction);
      execContextMenu(menu, event->globalPos());
    }
    return;
  }
  // if creating a transition
  if (isCreatingTransition()) {
    QMenu menu(MainWindow::instance());
    menu.addAction(mpSetInitialStateAction);
    menu.addSeparator();
    menu.addAction(mpCancelTransitionAction);
    execContextMenu(menu, event->globalPos());
    return;
  }
  // if some item is right clicked then don't show graphics view context menu
  if (!itemAt(event->pos())) {
    QMenu menu;
    mContextMenuStartPosition = mapToScene(mapFromGlobal(QCursor::pos()));
    mContextMenuStartPositionValid = true;
    if (mpModelWidget->getLibraryTreeItem()->isModelica()) {
      modelicaGraphicsViewContextMenu(&menu);
    } else if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
      omsGraphicsViewContextMenu(&menu);
    }
    menu.exec(event->globalPos());
    mContextMenuStartPosition = QPointF(0, 0);
    mContextMenuStartPositionValid = false;
    return; // return from it because at a time we only want one context menu.
  } else {  // if we click on some item.
    bool oneShapeSelected = false;
    bool oneComponentSelected = false;
    // if a shape is right clicked
    ShapeAnnotation *pShapeAnnotation = dynamic_cast<ShapeAnnotation*>(itemAt(event->pos()));
    Element *pComponent = 0;
    if (pShapeAnnotation && pShapeAnnotation->getGraphicsView()) {
      if (!pShapeAnnotation->isSelected()) {
        clearSelection(pShapeAnnotation);
      }
      oneShapeSelected = scene()->selectedItems().size() == 1;
    } else {
      // if a component is right clicked
      pComponent = elementAtPosition(event->pos());
      if (pComponent) {
        if (!pComponent->isSelected()) {
          clearSelection(pComponent);
        }
        oneComponentSelected = scene()->selectedItems().size() == 1;
      }
    }
    // construct context menu now
    QMenu menu;
    if (oneShapeSelected) {
      if (mpModelWidget->getLibraryTreeItem()->isModelica()) {
        modelicaOneShapeContextMenu(pShapeAnnotation, &menu);
      } else if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
        omsOneShapeContextMenu(pShapeAnnotation, &menu);
      }
    } else if (oneComponentSelected) {
      if (mpModelWidget->getLibraryTreeItem()->isModelica()) {
        modelicaOneComponentContextMenu(pComponent, &menu);
      } else if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
        // No context menu for component of type OMS connector i.e., input/output signal or OMS bus connector.
        if (pComponent->getLibraryTreeItem() && pComponent->getLibraryTreeItem()->isSSP()
            && pComponent->getLibraryTreeItem()->getOMSModelConnector()) {
          return;
        }
        omsOneComponentContextMenu(pComponent, &menu);
      }
    } else {
      if (mpModelWidget->getLibraryTreeItem()->isModelica()) {
        modelicaMultipleItemsContextMenu(&menu);
      } else if (mpModelWidget->getLibraryTreeItem()->isSSP()) {
        omsMultipleItemsContextMenu(&menu);
      }
    }
    // enable/disable common actions based on if any inherited item is selected
    bool noInheritedItemSelected = true;
    QList<QGraphicsItem*> graphicsItems = scene()->selectedItems();
    foreach (QGraphicsItem *pGraphicsItem, graphicsItems) {
      Element *pComponent = getElementFromQGraphicsItem(pGraphicsItem);
      if (pComponent) {
        Element *pRootComponent = pComponent->getRootParentElement();
        if (pRootComponent && pRootComponent->isInheritedElement() && pRootComponent->isSelected()) {
          noInheritedItemSelected = false;
        }
      } else if (ShapeAnnotation *pShapeAnnotation = dynamic_cast<ShapeAnnotation*>(pGraphicsItem)) {
        if (pShapeAnnotation->isInheritedShape() && pShapeAnnotation->isSelected()) {
          noInheritedItemSelected = false;
        }
      }
    }
    bool isSystemLibrary = mpModelWidget->getLibraryTreeItem()->isSystemLibrary();
    bool isElementMode = mpModelWidget->isElementMode();
    mpManhattanizeAction->setEnabled(noInheritedItemSelected && !isSystemLibrary && !isElementMode);
    mpDeleteAction->setEnabled(noInheritedItemSelected && !isSystemLibrary && !isElementMode);
    mpCutAction->setEnabled(noInheritedItemSelected && !isSystemLibrary && !isElementMode);
    mpDuplicateAction->setEnabled(noInheritedItemSelected && !isSystemLibrary && !isElementMode);
    mpRotateClockwiseAction->setEnabled(noInheritedItemSelected && !isSystemLibrary && !isElementMode);
    mpRotateAntiClockwiseAction->setEnabled(noInheritedItemSelected && !isSystemLibrary && !isElementMode);
    mpFlipHorizontalAction->setEnabled(noInheritedItemSelected && !isSystemLibrary && !isElementMode);
    mpFlipVerticalAction->setEnabled(noInheritedItemSelected && !isSystemLibrary && !isElementMode);
    mpCreateModelFromSelectionAction->setEnabled(noInheritedItemSelected && !isSystemLibrary && !isElementMode && !isVisualizationView());
    menu.exec(event->globalPos());
    return; // return from it because at a time we only want one context menu.
  }
  QGraphicsView::contextMenuEvent(event);
}

void GraphicsView::resizeEvent(QResizeEvent *event)
{
  fitInViewInternal();
  QGraphicsView::resizeEvent(event);
}

/*!
 * \brief GraphicsView::wheelEvent
 * Reimplementation of QGraphicsView::wheelEvent.
 * Allows zooming with mouse.
 * \param event
 */
void GraphicsView::wheelEvent(QWheelEvent *event)
{
  static QPoint angleDelta = QPoint(0, 0);
  angleDelta += event->angleDelta();
  QPoint numDegrees = angleDelta / 8;
  QPoint numSteps = numDegrees / 15; // see QWheelEvent documentation
  if (numSteps.x() != 0 || numSteps.y() != 0) {
    angleDelta = QPoint(0, 0);
    const bool horizontal = qAbs(event->angleDelta().x()) > qAbs(event->angleDelta().y());
    bool controlModifier = event->modifiers().testFlag(Qt::ControlModifier);
    bool shiftModifier = event->modifiers().testFlag(Qt::ShiftModifier);
    // If Ctrl key is pressed and user has scrolled vertically then Zoom In/Out based on the scroll distance.
    if (!horizontal && numSteps.y() != 0 && controlModifier) {
      if (numSteps.y() > 0) {
        zoomIn();
      } else {
        zoomOut();
      }
    } else if (horizontal) { // If user has scrolled horizontally then scroll the horizontal scrollbars.
      horizontalScrollBar()->setValue(horizontalScrollBar()->value() - event->angleDelta().x());
    } else if (!horizontal && shiftModifier) { // If Shift key is pressed and user has scrolled vertically then scroll the horizontal scrollbars.
      horizontalScrollBar()->setValue(horizontalScrollBar()->value() - event->angleDelta().y());
    } else if (!horizontal) { // If user has scrolled vertically then scroll the vertical scrollbars.
      verticalScrollBar()->setValue(verticalScrollBar()->value() - event->angleDelta().y());
    } else {
      QGraphicsView::wheelEvent(event);
    }
  }
}

static QString positionLabelNumber(qreal value)
{
  // two decimals at most; also hides rounding noise of rotations and -0
  return QString::number(qRound(value * 100) / 100.0);
}

/*!
 * \brief GraphicsView::updatePositionLabel
 * Shows the last mouse position of the view in the status bar.
 * If items are selected, also shows the origin and size of their placement and the distance they are dragged.
 */
void GraphicsView::updatePositionLabel()
{
  QStringList fields;
  int selectedItemsCount = 0;
  QPointF origin;
  QRectF selectionRect;
  QPointF delta;
  foreach (QGraphicsItem *pItem, scene()->selectedItems()) {
    if (pItem->parentItem()) {
      continue;
    }
    QPointF itemOrigin;
    qreal rotation;
    QRectF rect;
    if (Element *pElement = dynamic_cast<Element*>(pItem)) {
      if (!pElement->mTransformation.isValid()) {
        continue;
      }
      const ExtentAnnotation extent = pElement->mTransformation.getExtent();
      itemOrigin = pElement->mTransformation.getOrigin();
      rotation = pElement->mTransformation.getRotateAngle();
      rect = QRectF(extent.at(0), extent.at(1)).normalized();
    } else if (ShapeAnnotation *pShapeAnnotation = dynamic_cast<ShapeAnnotation*>(pItem)) {
      const QVector<QPointF> &points = pShapeAnnotation->getPoints();
      itemOrigin = pShapeAnnotation->getOrigin();
      rotation = pShapeAnnotation->getRotation();
      rect = points.isEmpty() ? pShapeAnnotation->getBoundingRect().normalized() : QPolygonF(points).boundingRect();
    } else {
      continue;
    }
    // pos() is the offset of an item that is dragged but not yet moved in the annotation.
    itemOrigin += pItem->pos();
    if (!pItem->pos().isNull()) {
      delta = pItem->pos();
    }
    // Placement points are relative to the origin and rotated around it.
    rect = QTransform().translate(itemOrigin.x(), itemOrigin.y()).rotate(rotation).mapRect(rect);
    selectionRect = selectedItemsCount == 0 ? rect : selectionRect.united(rect);
    origin = itemOrigin;
    selectedItemsCount++;
  }
  if (selectedItemsCount > 0) {
    if (selectedItemsCount > 1) {
      origin = selectionRect.center();
    }
    fields << QString("Origin: %1, %2").arg(positionLabelNumber(origin.x()), positionLabelNumber(origin.y()));
    fields << QString("Size: %1 x %2").arg(positionLabelNumber(selectionRect.width()), positionLabelNumber(selectionRect.height()));
    if (isMovingComponentsAndShapes() && !delta.isNull()) {
      fields << QString("Delta: %1, %2").arg(positionLabelNumber(delta.x()), positionLabelNumber(delta.y()));
    }
  }
  if (mHasLastMouseScenePosition) {
    fields << QString("X: %1, Y: %2").arg(mLastMouseScenePosition.x()).arg(mLastMouseScenePosition.y());
  }
  MainWindow::instance()->getPositionLabel()->setText(fields.join(" | "));
}

WelcomePageWidget::WelcomePageWidget(QWidget *pParent)
  : QWidget(pParent)
{
  // main frame
  QFrame *pMainFrame = new QFrame;
  pMainFrame->setContentsMargins(0, 0, 0, 0);
  pMainFrame->setStyleSheet(Style::welcomePageMainFrameStyleSheet());
  // top frame
  QFrame *pTopFrame = new QFrame;
  pTopFrame->setStyleSheet("QFrame{background-color: qlineargradient(x1: 0, y1: 0, x2: 0, y2: 1, stop: 0 #828282, stop: 1 #5e5e5e);}");
  // top frame pixmap
  Label *pPixmapLabel = new Label;
  QPixmap pixmap(":/Resources/icons/omedit.png");
  pPixmapLabel->setPixmap(pixmap.scaled(40, 38, Qt::KeepAspectRatio, Qt::SmoothTransformation));
  pPixmapLabel->setStyleSheet("background-color : transparent;");
  // top frame heading
  Label *pHeadingLabel = Utilities::getHeadingLabel(QString(Helper::applicationName).append(" - ").append(Helper::applicationIntroText));
  pHeadingLabel->setStyleSheet("background-color : transparent; color : white;");
#ifndef Q_OS_MACOS
  pHeadingLabel->setGraphicsEffect(new QGraphicsDropShadowEffect);
#endif
  pHeadingLabel->setElideMode(Qt::ElideMiddle);
  // top frame layout
  QHBoxLayout *pTopFrameLayout = new QHBoxLayout;
  pTopFrameLayout->setAlignment(Qt::AlignLeft);
  // keep the top frame slim so that the recent lists and the news get the vertical space
  pTopFrameLayout->setContentsMargins(9, 2, 9, 2);
  pTopFrameLayout->addWidget(pPixmapLabel);
  pTopFrameLayout->addWidget(pHeadingLabel);
  pTopFrame->setLayout(pTopFrameLayout);
  // RecentFiles Frame
  QFrame *pRecentFilesFrame = new QFrame;
  pRecentFilesFrame->setFrameShape(QFrame::StyledPanel);
  pRecentFilesFrame->setStyleSheet(Style::welcomePagePanelStyleSheet());
  // recent items list
  Label *pRecentFilesLabel = Utilities::getHeadingLabel(tr("Recent Files"));
  mpNoRecentFileLabel = new Label(tr("No recent files found."));
  mpRecentItemsListWidget = new QListWidget;
  mpRecentItemsListWidget->setObjectName("RecentItemsList");
  mpRecentItemsListWidget->setContentsMargins(0, 0, 0, 0);
  mpRecentItemsListWidget->setFrameStyle(QFrame::NoFrame);
  mpRecentItemsListWidget->setViewMode(QListView::ListMode);
  mpRecentItemsListWidget->setMovement(QListView::Static);
  mpRecentItemsListWidget->setIconSize(Helper::iconSize);
  mpRecentItemsListWidget->setCurrentRow(0, QItemSelectionModel::Select);
  QPushButton *pClearRecentFilesListButton = new QPushButton(tr("Clear Recent Files"));
  pClearRecentFilesListButton->setStyleSheet("QPushButton{padding: 5px 15px 5px 15px;}");
  connect(pClearRecentFilesListButton, &QPushButton::clicked, MainWindow::instance(), &MainWindow::clearRecentFilesList);
  // RecentFiles Frame layout. The clear button sits in the heading row so that the list gets the whole frame.
  QHBoxLayout *recentFilesHeadingHBLayout = new QHBoxLayout;
  recentFilesHeadingHBLayout->addWidget(pRecentFilesLabel, 1, Qt::AlignLeft);
  recentFilesHeadingHBLayout->addWidget(pClearRecentFilesListButton, 0, Qt::AlignRight);
  QVBoxLayout *recentFilesFrameVBLayout = new QVBoxLayout;
  recentFilesFrameVBLayout->addLayout(recentFilesHeadingHBLayout);
  recentFilesFrameVBLayout->addWidget(mpNoRecentFileLabel);
  recentFilesFrameVBLayout->addWidget(mpRecentItemsListWidget);
  pRecentFilesFrame->setLayout(recentFilesFrameVBLayout);
  // RecentModels Frame
  QFrame *pRecentModelsFrame = new QFrame;
  pRecentModelsFrame->setFrameShape(QFrame::StyledPanel);
  pRecentModelsFrame->setStyleSheet(Style::welcomePagePanelStyleSheet());
  // recent models list. The models opened in the model view are kept in their own list so that
  // the recent files list is not cluttered with them.
  Label *pRecentModelsLabel = Utilities::getHeadingLabel(tr("Recent Models"));
  mpNoRecentModelLabel = new Label(tr("No recent models found."));
  mpRecentModelItemsListWidget = new QListWidget;
  mpRecentModelItemsListWidget->setObjectName("RecentModelItemsList");
  mpRecentModelItemsListWidget->setContentsMargins(0, 0, 0, 0);
  mpRecentModelItemsListWidget->setFrameStyle(QFrame::NoFrame);
  mpRecentModelItemsListWidget->setViewMode(QListView::ListMode);
  mpRecentModelItemsListWidget->setMovement(QListView::Static);
  mpRecentModelItemsListWidget->setIconSize(Helper::iconSize);
  mpRecentModelItemsListWidget->setCurrentRow(0, QItemSelectionModel::Select);
  connect(mpRecentModelItemsListWidget, &QListWidget::itemClicked, this, &WelcomePageWidget::openRecentModelItem);
  QPushButton *pClearRecentModelsListButton = new QPushButton(Helper::clearRecentModels);
  pClearRecentModelsListButton->setStyleSheet("QPushButton{padding: 5px 15px 5px 15px;}");
  connect(pClearRecentModelsListButton, &QPushButton::clicked, MainWindow::instance(), &MainWindow::clearRecentModelsList);
  // RecentModels Frame layout. The clear button sits in the heading row so that the list gets the whole frame.
  QHBoxLayout *recentModelsHeadingHBLayout = new QHBoxLayout;
  recentModelsHeadingHBLayout->addWidget(pRecentModelsLabel, 1, Qt::AlignLeft);
  recentModelsHeadingHBLayout->addWidget(pClearRecentModelsListButton, 0, Qt::AlignRight);
  QVBoxLayout *recentModelsFrameVBLayout = new QVBoxLayout;
  recentModelsFrameVBLayout->addLayout(recentModelsHeadingHBLayout);
  recentModelsFrameVBLayout->addWidget(mpNoRecentModelLabel);
  recentModelsFrameVBLayout->addWidget(mpRecentModelItemsListWidget);
  pRecentModelsFrame->setLayout(recentModelsFrameVBLayout);
  // LatestNews Frame
  mpLatestNewsFrame = new QFrame;
  mpLatestNewsFrame->setFrameShape(QFrame::StyledPanel);
  mpLatestNewsFrame->setStyleSheet(Style::welcomePagePanelStyleSheet());
  /* Read the show latest news settings */
  if (!OptionsDialog::instance()->getGeneralSettingsPage()->getShowLatestNewsCheckBox()->isChecked()) {
    mpLatestNewsFrame->setVisible(false);
  }
  // latest news
  Label *pLatestNewsLabel = Utilities::getHeadingLabel(tr("Latest News & Events"));
  mpNoLatestNewsLabel = new Label;
  mpLatestNewsListWidget = new QListWidget;
  mpLatestNewsListWidget->setObjectName("LatestNewsList");
  mpLatestNewsListWidget->setContentsMargins(0, 0, 0, 0);
  mpLatestNewsListWidget->setFrameStyle(QFrame::NoFrame);
  mpLatestNewsListWidget->setViewMode(QListView::ListMode);
  mpLatestNewsListWidget->setMovement(QListView::Static);
  mpLatestNewsListWidget->setIconSize(Helper::iconSize);
  mpLatestNewsListWidget->setCurrentRow(0, QItemSelectionModel::Select);
  QPushButton *pReloadLatestNewsButton = new QPushButton(Helper::reload);
  pReloadLatestNewsButton->setStyleSheet("QPushButton{padding: 5px 15px 5px 15px;}");
  connect(pReloadLatestNewsButton, &QPushButton::clicked, this, &WelcomePageWidget::addLatestNewsListItems);
  Label *pVisitWebsiteLabel = new Label(tr("For more details visit our website <u><a href=\"http://www.openmodelica.org\">www.openmodelica.org</a></u>"));
  pVisitWebsiteLabel->setTextFormat(Qt::RichText);
  pVisitWebsiteLabel->setTextInteractionFlags(pVisitWebsiteLabel->textInteractionFlags() | Qt::LinksAccessibleByMouse | Qt::LinksAccessibleByKeyboard);
  pVisitWebsiteLabel->setOpenExternalLinks(true);
  connect(mpLatestNewsListWidget, &QListWidget::itemClicked, this, &WelcomePageWidget::openLatestNewsItem);
  // Latest News Frame layout
  QVBoxLayout *latestNewsFrameVBLayout = new QVBoxLayout;
  latestNewsFrameVBLayout->addWidget(pLatestNewsLabel);
  latestNewsFrameVBLayout->addWidget(mpNoLatestNewsLabel);
  latestNewsFrameVBLayout->addWidget(mpLatestNewsListWidget);
  QHBoxLayout *latestNewsFrameHBLayout = new QHBoxLayout;
  latestNewsFrameHBLayout->addWidget(pReloadLatestNewsButton, 0, Qt::AlignLeft);
  latestNewsFrameHBLayout->addWidget(pVisitWebsiteLabel, 0, Qt::AlignRight);
  latestNewsFrameVBLayout->addLayout(latestNewsFrameHBLayout);
  mpLatestNewsFrame->setLayout(latestNewsFrameVBLayout);
  // create http object for request
  mpLatestNewsNetworkAccessManager = new NetworkAccessManager;
  connect(mpLatestNewsNetworkAccessManager, &QNetworkAccessManager::finished, this, &WelcomePageWidget::readLatestNewsXML);
  addLatestNewsListItems();
  // splitter
  mpSplitter = new QSplitter;
  /* Read the welcome page view settings */
  switch (OptionsDialog::instance()->getGeneralSettingsPage()->getWelcomePageView()) {
    case 2:
      mpSplitter->setOrientation(Qt::Vertical);
      break;
    case 1:
    default:
      mpSplitter->setOrientation(Qt::Horizontal);
      break;
  }
  mpSplitter->setChildrenCollapsible(false);
  mpSplitter->setHandleWidth(4);
  mpSplitter->setContentsMargins(0, 0, 0, 0);
  // the recent files and the recent models are split by a horizontal line, one list above the other.
  mpRecentSplitter = new QSplitter;
  mpRecentSplitter->setOrientation(Qt::Vertical);
  mpRecentSplitter->setChildrenCollapsible(false);
  mpRecentSplitter->setHandleWidth(4);
  mpRecentSplitter->setContentsMargins(0, 0, 0, 0);
  mpRecentSplitter->addWidget(pRecentFilesFrame);
  mpRecentSplitter->addWidget(pRecentModelsFrame);
  mpSplitter->addWidget(mpRecentSplitter);
  mpSplitter->addWidget(mpLatestNewsFrame);
  // Read the welcome page splitters state
  QSettings *pSettings = Utilities::getApplicationSettings();
  mpSplitter->restoreState(pSettings->value("welcomePage/splitterState").toByteArray());
  mpRecentSplitter->restoreState(pSettings->value("welcomePage/recentSplitterState").toByteArray());
  // bottom frame
  QFrame *pBottomFrame = new QFrame;
  pBottomFrame->setStyleSheet("QFrame{background-color: qlineargradient(x1: 0, y1: 0, x2: 0, y2: 1, stop: 0 #828282, stop: 1 #5e5e5e);}");
  // bottom frame create and open buttons buttons
  const QString buttonStyleSheet = "QPushButton{padding: 5px 15px 5px 15px;}";
  QPushButton *pCreateModelButton = new QPushButton(Helper::createNewModelicaClass);
  pCreateModelButton->setStyleSheet(buttonStyleSheet);
  connect(pCreateModelButton, &QPushButton::clicked, MainWindow::instance(), &MainWindow::createNewModelicaClass);
  QPushButton *pOpenModelButton = new QPushButton(Helper::openModelicaFiles);
  pOpenModelButton->setStyleSheet(buttonStyleSheet);
  connect(pOpenModelButton, &QPushButton::clicked, MainWindow::instance(), &MainWindow::openModelicaFile);
  QPushButton *pSystemLibrariesButton = new QPushButton(tr("System Libraries"));
  pSystemLibrariesButton->setStyleSheet(buttonStyleSheet);
  pSystemLibrariesButton->setMenu(MainWindow::instance()->getLibrariesMenu());
  QPushButton *pInstallLibraryButton = new QPushButton(Helper::installLibrary);
  pInstallLibraryButton->setStyleSheet(buttonStyleSheet);
  connect(pInstallLibraryButton, &QPushButton::clicked, MainWindow::instance(), &MainWindow::openInstallLibraryDialog);
  // bottom frame layout
  QHBoxLayout *pBottomFrameLayout = new QHBoxLayout;
  pBottomFrameLayout->setAlignment(Qt::AlignLeft);
  // keep the bottom frame as slim as the top frame
  pBottomFrameLayout->setContentsMargins(9, 2, 9, 2);
  pBottomFrameLayout->addWidget(pCreateModelButton);
  pBottomFrameLayout->addWidget(pOpenModelButton);
  pBottomFrameLayout->addWidget(pSystemLibrariesButton);
  pBottomFrameLayout->addWidget(pInstallLibraryButton);
  pBottomFrame->setLayout(pBottomFrameLayout);
  // vertical layout for frames
  QVBoxLayout *verticalLayout = new QVBoxLayout;
  verticalLayout->setSpacing(4);
  verticalLayout->setContentsMargins(0, 0, 0, 0);
  verticalLayout->addWidget(pTopFrame, 0, Qt::AlignTop);
  verticalLayout->addWidget(mpSplitter, 1);
  // Issue #10235. Use QScrollArea so we can resize.
  QScrollArea *pBottomScrollArea = new QScrollArea;
  pBottomScrollArea->setFrameShape(QFrame::NoFrame);
  pBottomScrollArea->setBackgroundRole(QPalette::Base);
  pBottomScrollArea->setWidgetResizable(true);
  pBottomScrollArea->setWidget(pBottomFrame);
  // the buttons band is as slim as the band with the application name on top of the page
  pBottomScrollArea->setFixedHeight(pTopFrame->sizeHint().height());
  verticalLayout->addWidget(pBottomScrollArea, 0, Qt::AlignBottom);
  // main frame layout
  pMainFrame->setLayout(verticalLayout);
  QHBoxLayout *layout = new QHBoxLayout;
  layout->setContentsMargins(0, 0, 0, 0);
  layout->addWidget(pMainFrame);
  setLayout(layout);
}

/*!
 * \brief WelcomePageWidget::addRecentFilesListItems
 * Adds the recent file list items to list view.
 */
void WelcomePageWidget::addRecentFilesListItems()
{
  // remove list items first
  mpRecentItemsListWidget->clear();
  QSettings *pSettings = Utilities::getApplicationSettings();
  QList<QVariant> files = pSettings->value("recentFilesList/files").toList();
  int recentFilesSize = OptionsDialog::instance()->getGeneralSettingsPage()->getRecentFilesAndLatestNewsSizeSpinBox()->value();
  int numRecentFiles = qMin(files.size(), recentFilesSize);
  for (int i = 0; i < numRecentFiles; ++i) {
    RecentFile recentFile = qvariant_cast<RecentFile>(files[i]);
    QListWidgetItem *listItem = new QListWidgetItem(mpRecentItemsListWidget);
    listItem->setText(QString());
    listItem->setData(Qt::UserRole, recentFile.encoding);
    listItem->setData(Qt::UserRole + 1, recentFile.fileName);

    QWidget *pItemWidget = new QWidget(mpRecentItemsListWidget);
    QHBoxLayout *pItemLayout = new QHBoxLayout(pItemWidget);
    pItemLayout->setContentsMargins(0, 0, 0, 0);
    pItemLayout->setSpacing(0);

    QToolButton *pOpenButton = new QToolButton(pItemWidget);
    pOpenButton->setObjectName("RecentFileOpenButton");
    pOpenButton->setToolButtonStyle(Qt::ToolButtonTextBesideIcon);
    pOpenButton->setIcon(ResourceCache::getIcon(":/Resources/icons/next.svg"));
    pOpenButton->setIconSize(Helper::iconSize);
    pOpenButton->setText(recentFile.fileName);
    pOpenButton->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
    pOpenButton->setAutoRaise(true);
    connect(pOpenButton, &QToolButton::clicked, this, [this, listItem]() { openRecentFileItem(listItem); });

    QToolButton *pCopyButton = new QToolButton(pItemWidget);
    pCopyButton->setObjectName("RecentFileCopyButton");
    pCopyButton->setIcon(ResourceCache::getIcon(":/Resources/icons/copy.svg"));
    pCopyButton->setIconSize(Helper::iconSize);
    pCopyButton->setFixedSize(Helper::iconSize + QSize(8, 0));
    pCopyButton->setAutoRaise(true);
    pCopyButton->setToolTip(Helper::copy);
    QTimer *pCopyTimer = new QTimer(pCopyButton);
    pCopyTimer->setSingleShot(true);
    connect(pCopyButton, &QToolButton::clicked, this, [pCopyButton, pCopyTimer, listItem]() {
      QApplication::clipboard()->setText(listItem->data(Qt::UserRole + 1).toString());
      pCopyButton->setIcon(ResourceCache::getIcon(":/Resources/icons/check.svg"));
      pCopyTimer->start(1000);
    });
    connect(pCopyTimer, &QTimer::timeout, pCopyButton, [pCopyButton]() {
      pCopyButton->setIcon(ResourceCache::getIcon(":/Resources/icons/copy.svg"));
    });

    pItemLayout->addWidget(pOpenButton);
    pItemLayout->addWidget(pCopyButton);
    mpRecentItemsListWidget->setItemWidget(listItem, pItemWidget);
    listItem->setSizeHint(pItemWidget->sizeHint());
  }
  if (numRecentFiles > 0) {
    mpNoRecentFileLabel->setVisible(false);
  } else {
    mpNoRecentFileLabel->setVisible(true);
  }
}

/*!
 * \brief WelcomePageWidget::addRecentModelsListItems
 * Adds the recent models list items to list view.
 */
void WelcomePageWidget::addRecentModelsListItems()
{
  // remove list items first
  mpRecentModelItemsListWidget->clear();
  QSettings *pSettings = Utilities::getApplicationSettings();
  QList<QVariant> models = pSettings->value("recentModelsList/models").toList();
  int recentModelsSize = OptionsDialog::instance()->getGeneralSettingsPage()->getRecentFilesAndLatestNewsSizeSpinBox()->value();
  int numRecentModels = qMin(models.size(), recentModelsSize);
  for (int i = 0; i < numRecentModels; ++i) {
    RecentFile recentModel = qvariant_cast<RecentFile>(models[i]);
    QListWidgetItem *listItem = new QListWidgetItem(mpRecentModelItemsListWidget);
    listItem->setIcon(ResourceCache::getIcon(":/Resources/icons/next.svg"));
    listItem->setText(recentModel.fileName);
    listItem->setData(Qt::UserRole, recentModel.encoding);
    listItem->setData(Qt::UserRole + 1, recentModel.path);
  }
  if (numRecentModels > 0) {
    mpNoRecentModelLabel->setVisible(false);
  } else {
    mpNoRecentModelLabel->setVisible(true);
  }
}

QFrame* WelcomePageWidget::getLatestNewsFrame()
{
  return mpLatestNewsFrame;
}

QSplitter* WelcomePageWidget::getSplitter()
{
  return mpSplitter;
}

QSplitter* WelcomePageWidget::getRecentSplitter()
{
  return mpRecentSplitter;
}

void WelcomePageWidget::addLatestNewsListItems()
{
  mpLatestNewsListWidget->clear();
#if !defined(__EMSCRIPTEN__)
  /* if show latest news settings is not set then don't fetch the latest news items. */
  if (OptionsDialog::instance()->getGeneralSettingsPage()->getShowLatestNewsCheckBox()->isChecked()) {
    QUrl newsUrl("https://openmodelica.org/tags/news/index.xml");
    mpLatestNewsNetworkAccessManager->get(QNetworkRequest(newsUrl));
  }
#else
  // Cross-origin fetch is CORS-blocked on wasm and the failed XHR crashes the
  // Qt event dispatcher; skip news on the web build.
  mpNoLatestNewsLabel->setVisible(true);
  mpNoLatestNewsLabel->setText(tr("Latest news is unavailable in the web version."));
#endif
}

void WelcomePageWidget::readLatestNewsXML(QNetworkReply *pNetworkReply)
{
  int maxNewsSize = OptionsDialog::instance()->getGeneralSettingsPage()->getRecentFilesAndLatestNewsSizeSpinBox()->value();
  if (pNetworkReply->error() == QNetworkReply::HostNotFoundError) {
    mpNoLatestNewsLabel->setVisible(true);
    mpNoLatestNewsLabel->setText(tr("No news without an internet connection."));
  } else if (pNetworkReply->error() == QNetworkReply::NoError) {
    QByteArray response(pNetworkReply->readAll());
    QXmlStreamReader xml(response);
    int count = 0;
    QString title, link;
    QDateTime pubDateTime, endDateTime;
    while (!xml.atEnd()) {
      mpNoLatestNewsLabel->setVisible(false);
      xml.readNext();
      if (xml.tokenType() == QXmlStreamReader::StartElement) {
        if (xml.name() == QString("item")) {
          title = "";
          link = "";
          pubDateTime = QDateTime();
          endDateTime = QDateTime();
          // read everything inside item
          xml.readNext();
          if (xml.name() == QString("title")) {
            title = xml.readElementText();
          }
          xml.readNext();
          if (xml.name() == QString("link")) {
            link = xml.readElementText();
          }
          xml.readNext();
          if (xml.name() == QString("pubDate")) {
            pubDateTime = QDateTime::fromString(xml.readElementText(), Qt::RFC2822Date);
          }
          xml.readNext();
          if (xml.name() == QString("endDate")) {
            endDateTime = QDateTime::fromString(xml.readElementText(), Qt::RFC2822Date);
          }
        }
      } else if (xml.tokenType() == QXmlStreamReader::EndElement) {
        if (xml.name() == QString("item")) {
          // add the item to the list view
          QListWidgetItem *listItem = new QListWidgetItem(mpLatestNewsListWidget);
          listItem->setIcon(ResourceCache::getIcon(":/Resources/icons/next.svg"));
          QString itemTitle;
          if (pubDateTime.isValid() && endDateTime.isValid()) {
            itemTitle = QLocale::c().toString(pubDateTime, "yyyy-MM-dd") % " - " % QLocale::c().toString(endDateTime, "yyyy-MM-dd") % " " % title;
          } else if (pubDateTime.isValid()) {
            itemTitle = QLocale::c().toString(pubDateTime, "yyyy-MM-dd") % " " % title;
          } else {
            itemTitle = title;
          }
          listItem->setText(itemTitle);
          listItem->setData(Qt::UserRole, link);
          count++;
          // if reached max news size
          if (count >= maxNewsSize) {
            break;
          }
        }
      }
    }
  } else {
    mpNoLatestNewsLabel->setVisible(true);
    mpNoLatestNewsLabel->setText(QString(Helper::error).append(" - ").append(pNetworkReply->errorString()));
  }
  pNetworkReply->deleteLater();
}

void WelcomePageWidget::openRecentFileItem(QListWidgetItem *pItem)
{
  MainWindow::instance()->openFileFetchingFromCloud(pItem->data(Qt::UserRole + 1).toString(),
                                                    pItem->data(Qt::UserRole).toString());
}

void WelcomePageWidget::openRecentModelItem(QListWidgetItem *pItem)
{
  MainWindow::instance()->showRecentModel(pItem->text(), pItem->data(Qt::UserRole).toString(), pItem->data(Qt::UserRole + 1).toString());
}

void WelcomePageWidget::openLatestNewsItem(QListWidgetItem *pItem)
{
  QUrl url(pItem->data(Qt::UserRole).toString());
  QDesktopServices::openUrl(url);
}

/*!
 * \class UndoStack
 * \brief Subclass QUndoStack.\n
 * We need to handle which commands to push to the stack.
 */
/*!
 * \brief UndoStack::UndoStack
 * \param parent
 */
UndoStack::UndoStack(QObject *parent)
  : QUndoStack(parent)
{
  mEnabled = true;
}

/*!
 * \brief UndoStack::push
 * \param cmd
 */
void UndoStack::push(UndoCommand *cmd)
{
  /* We only push the commands to the stack when its enabled.
   * When the stack is not enabled we don't push the command but we do execute the command.
   * Most of such cases are when loading and opening a class. The operations performed at that time are not needed on the stack.
   * This is needed since we don't want to call clear on the stack.
   */
  if (isEnabled()) {
    /* If the stack is enabled then call the command redo function to check if the command fails or not.
     * If the command fails then delete it and don't push to the stack.
     * If the command doesn't fail then disable it and push to the stack. We need to disable it since QUndoStack::push() calls the
     * command redo function and we already called redo once so we don't want to call it here.
     * Enable the command after the push is done.
     */
    cmd->redoInternal();
    if (cmd->isFailed()) {
      delete cmd;
    } else {
      cmd->setEnabled(false);
      QUndoStack::push(cmd);
      cmd->setEnabled(true);
    }
  } else {
    cmd->redo();
  }
}

ModelWidget::ModelWidget(LibraryTreeItem* pLibraryTreeItem, ModelWidgetContainer *pModelWidgetContainer)
  : QWidget(pModelWidgetContainer), mpModelWidgetContainer(pModelWidgetContainer), mpModelInstance(0), mpLibraryTreeItem(pLibraryTreeItem),
    mpUndoStack(0), mpUndoView(0), mpEditor(0), mDiagramViewLoaded(false), mCreateModelWidgetComponents(false)
{
  // create widgets based on library type
  if (mpLibraryTreeItem->isModelica()) {
    // icon graphics framework
    mpIconGraphicsScene = new GraphicsScene(StringHandler::Icon, this);
    mpIconGraphicsView = new GraphicsView(StringHandler::Icon, this);
    mpIconGraphicsView->setScene(mpIconGraphicsScene);
    mpIconGraphicsView->hide();
    // diagram graphics framework
    mpDiagramGraphicsScene = new GraphicsScene(StringHandler::Diagram, this);
    mpDiagramGraphicsView = new GraphicsView(StringHandler::Diagram, this);
    mpDiagramGraphicsView->setScene(mpDiagramGraphicsScene);
    mpDiagramGraphicsView->hide();
    createUndoStack();
    loadModelInstance(true, ModelInfo());
    /* Ticket:5620
     * Hack to make the operations like moving objects with keys faster.
     * We don't update the model directly instead we start a timer.
     * Update the model on the timer timeout function. The timer is singleshot and ensures atleast one time run of updateModel().
     * Bundles the several operations together by calling timer start function before the timer is timed out.
     */
    mUpdateModelTimer.setSingleShot(true);
    mUpdateModelTimer.setInterval(500);
    connect(&mUpdateModelTimer, &QTimer::timeout, this, &ModelWidget::updateModel);
  } else if (mpLibraryTreeItem->isSSP()) {
    // icon graphics framework
    if (mpLibraryTreeItem->isSystemElement() || mpLibraryTreeItem->isComponentElement() || mpLibraryTreeItem->isTableComponent()) {
      mpIconGraphicsScene = new GraphicsScene(StringHandler::Icon, this);
      mpIconGraphicsView = new GraphicsView(StringHandler::Icon, this);
      mpIconGraphicsView->setScene(mpIconGraphicsScene);
      mpIconGraphicsView->hide();
    } else {
      mpIconGraphicsScene = 0;
      mpIconGraphicsView = 0;
    }
    // diagram graphics framework
    mpDiagramGraphicsScene = new GraphicsScene(StringHandler::Diagram, this);
    mpDiagramGraphicsView = new GraphicsView(StringHandler::Diagram, this);
    mpDiagramGraphicsView->setScene(mpDiagramGraphicsScene);
    mpDiagramGraphicsView->hide();
    mpLibraryTreeItem->getClassText(MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel());
    createUndoStack();
    drawOMSModelIconElements();
  } else {
    // icon graphics framework
    mpIconGraphicsScene = 0;
    mpIconGraphicsView = 0;
    // diagram graphics framework
    mpDiagramGraphicsScene = 0;
    mpDiagramGraphicsView = 0;
  }
}

ModelWidget::~ModelWidget()
{
  /* The children are deleted after this destructor and can emit signals connected to this object,
   * e.g., the scenes emit selectionChanged() while they remove their items and QUndoStack emits indexChanged() when it is cleared.
   */
  if (mpIconGraphicsScene) {
    mpIconGraphicsScene->disconnect(this);
  }
  if (mpDiagramGraphicsScene) {
    mpDiagramGraphicsScene->disconnect(this);
  }
  if (mpUndoStack) {
    mpUndoStack->disconnect(this);
  }
  if (mpEditor) {
    mpEditor->getPlainTextEdit()->document()->disconnect(this);
  }
  if (mpModelInstance) {
    delete mpModelInstance;
  }
}

void ModelWidget::addDependsOnModel(const QString &dependsOnModel)
{
  if (!mDependsOnModelsList.contains(dependsOnModel)) {
    mDependsOnModelsList.append(dependsOnModel);
    connect(MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel(), &LibraryTreeModel::modelStateChanged,
            this, &ModelWidget::updateModelIfDependsOn, Qt::UniqueConnection);
  }
}

/*!
 * \brief ModelWidget::drawModelIconDiagramShapes
 * Draws the model shapes.
 * \param shapes
 * \param pGraphicsView
 */
void ModelWidget::drawModelIconDiagramShapes(QStringList shapes, GraphicsView *pGraphicsView, bool select)
{
  foreach (QString shape, shapes) {
    ShapeAnnotation *pShapeAnnotation = 0;
    if (shape.startsWith("Line")) {
      shape = shape.mid(QString("Line").length());
      shape = StringHandler::removeFirstLastParentheses(shape);
      pShapeAnnotation = new LineAnnotation(shape, pGraphicsView);
    } else if (shape.startsWith("Polygon")) {
      shape = shape.mid(QString("Polygon").length());
      shape = StringHandler::removeFirstLastParentheses(shape);
      pShapeAnnotation = new PolygonAnnotation(shape, pGraphicsView);
    } else if (shape.startsWith("Rectangle")) {
      shape = shape.mid(QString("Rectangle").length());
      shape = StringHandler::removeFirstLastParentheses(shape);
      pShapeAnnotation = new RectangleAnnotation(shape, pGraphicsView);
    } else if (shape.startsWith("Ellipse")) {
      shape = shape.mid(QString("Ellipse").length());
      shape = StringHandler::removeFirstLastParentheses(shape);
      pShapeAnnotation = new EllipseAnnotation(shape, pGraphicsView);
    } else if (shape.startsWith("Text")) {
      shape = shape.mid(QString("Text").length());
      shape = StringHandler::removeFirstLastParentheses(shape);
      pShapeAnnotation = new TextAnnotation(shape, pGraphicsView);
    } else if (shape.startsWith("Bitmap")) {
      /* create the bitmap shape */
      shape = shape.mid(QString("Bitmap").length());
      shape = StringHandler::removeFirstLastParentheses(shape);
      pShapeAnnotation = new BitmapAnnotation(mpLibraryTreeItem->mClassInformation.fileName, shape, pGraphicsView);
    }
    if (pShapeAnnotation) {
      pShapeAnnotation->drawCornerItems();
      pShapeAnnotation->setCornerItemsActiveOrPassive();
      pShapeAnnotation->applyTransformation();
      mpUndoStack->push(new AddShapeCommand(pShapeAnnotation));
      if (select) {
        pShapeAnnotation->setSelected(true);
      }
    }
  }
}

void ModelWidget::drawModel(const ModelInfo &modelInfo)
{
  mpIconGraphicsView->drawCoordinateSystem(modelInfo.mName.isEmpty());
  mpDiagramGraphicsView->drawCoordinateSystem(modelInfo.mName.isEmpty());
  clearDependsOnModels();
  disconnect(MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel(), &LibraryTreeModel::modelStateChanged, this, &ModelWidget::updateModelIfDependsOn);
  // if we are drawing the model inside the element mode and the parent element is extends so draw the element as inherited.
  ModelInstance::Element *pElement = mpModelInstance->getRootParentElement();
  if (pElement && pElement->isExtend()) {
    drawModelIconDiagram(mpModelInstance, true, modelInfo);
  } else {
    drawModelIconDiagram(mpModelInstance, false, modelInfo);
  }
  mpDiagramGraphicsView->handleCollidingConnections();
  /* Issue #12049
   * Show the error message when the getModelInstance returns empty JSON.
   */
  mpIconGraphicsView->removeErrorTextShape();
  mpDiagramGraphicsView->removeErrorTextShape();
  if (mpModelInstance->isModelJsonEmpty()) {
    mpIconGraphicsView->addErrorTextShape();
    mpDiagramGraphicsView->addErrorTextShape();
  }
}

void ModelWidget::drawModelIconDiagram(ModelInstance::Model *pModelInstance, bool inherited, const ModelInfo &modelInfo)
{
  QVector<ModelInstance::Element*> elements = pModelInstance->getElements();
  foreach (auto pElement, elements) {
    if (pElement->isExtend() && pElement->getModel()) {
      auto pExtend = dynamic_cast<ModelInstance::Extend*>(pElement);
      addDependsOnModel(pExtend->getModel()->getName());
      drawModelIconDiagram(pExtend->getModel(), true, modelInfo);
    }
  }

  mpIconGraphicsView->drawShapes(pModelInstance, inherited, modelInfo.mName.isEmpty());
  mpDiagramGraphicsView->drawShapes(pModelInstance, inherited, modelInfo.mName.isEmpty());
  mpDiagramGraphicsView->drawElements(pModelInstance, inherited, modelInfo);
  mpDiagramGraphicsView->drawConnections(pModelInstance, inherited, modelInfo);
  mpDiagramGraphicsView->drawTransitions(pModelInstance, inherited, modelInfo);
  mpDiagramGraphicsView->drawInitialStates(pModelInstance, inherited, modelInfo);
}

/*!
 * \brief ModelWidget::loadModelInstance
 * Calls getModelInstance and draws the model.
 * \param icon
 * \param modelInfo
 */
void ModelWidget::loadModelInstance(bool icon, const ModelInfo &modelInfo)
{
  // save the current ModelInstance pointer so we can delete it later.
  ModelInstance::Model *pOldModelInstance = mpModelInstance;
  // call getModelInstance
  const QJsonObject jsonObject = MainWindow::instance()->getOMCProxy()->getModelInstance(mpLibraryTreeItem->getNameStructure(), "", "", false, icon);
  QElapsedTimer timer;
  if (MainWindow::instance()->isNewApiProfiling()) {
    timer.start();
  }
  // set the new ModelInstance
  mpModelInstance = new ModelInstance::Model(jsonObject);
  if (MainWindow::instance()->isNewApiProfiling()) {
    double elapsed = (double)timer.elapsed() / 1000.0;
    MainWindow::instance()->writeNewApiProfiling(QString("Time for creating model structure %1 secs").arg(QString::number(elapsed, 'f', 6)));
    timer.restart();
  }
  // enable skip expression evaluation flag if we are drawing the icon only
  MainWindow::instance()->setSkipExpressionEvaluation(icon);
  // drawing
  drawModel(modelInfo);
  // disable skip expression evaluation flag
  MainWindow::instance()->setSkipExpressionEvaluation(false);
  if (MainWindow::instance()->isNewApiProfiling()) {
    double elapsed = (double)timer.elapsed() / 1000.0;
    MainWindow::instance()->writeNewApiProfiling(QString("Time for drawing graphical objects %1 secs").arg(QString::number(elapsed, 'f', 6)));
    MainWindow::instance()->writeNewApiProfiling("\n");
  }

  // delete the old ModelInstance
  if (pOldModelInstance) {
    delete pOldModelInstance;
  }
}

/*!
 * \brief ModelWidget::loadDiagramViewNAPI
 * Loads the diagram view if its not loaded before.
 */
void ModelWidget::loadDiagramViewNAPI()
{
  if (!mDiagramViewLoaded) {
    mDiagramViewLoaded = true;
    // clear graphical views
    clearGraphicsViews();
    // reset the CoordinateSystem
    if (mpIconGraphicsView) {
      mpIconGraphicsView->resetCoordinateSystem();
    }
    if (mpDiagramGraphicsView) {
      mpDiagramGraphicsView->resetCoordinateSystem();
    }
    loadModelInstance(false, ModelInfo());
    mpLibraryTreeItem->handleIconUpdated();
  }
}

/*!
 * \brief ModelWidget::detectMultipleDeclarations
 * detect multiple declarations of a element instance
 */
void ModelWidget::detectMultipleDeclarations()
{
  QVector<ModelInstance::Element*> elements = mpModelInstance->getElements();
  for (int i = 0 ; i < elements.size() ; i++) {
    for (int j = 0 ; j < elements.size() ; j++) {
      if (i == j) {
        j++;
        continue;
      }
      if (elements[i]->isComponent() && elements[j]->isComponent()) {
        auto pComponent1 = dynamic_cast<ModelInstance::Component*>(elements[i]);
        auto pComponent2 = dynamic_cast<ModelInstance::Component*>(elements[j]);
        if (pComponent1->getName().compare(pComponent2->getName()) == 0) {
          MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                                GUIMessages::getMessage(GUIMessages::MULTIPLE_DECLARATIONS_COMPONENT).arg(pComponent1->getName()),
                                                                Helper::scriptingKind, Helper::errorLevel));
          return;
        }
      }
    }
  }
}

/*!
 * \brief ModelWidget::loadWidgetComponents
 * Creates the widgets for the ModelWidget.
 */
void ModelWidget::createModelWidgetComponents()
{
  if (!mCreateModelWidgetComponents) {
    // icon view tool button
    mpIconViewToolButton = new QToolButton;
    mpIconViewToolButton->setText(Helper::iconView);
    mpIconViewToolButton->setIcon(ResourceCache::getIcon(":/Resources/icons/model.svg"));
    mpIconViewToolButton->setToolTip(Helper::iconView);
    mpIconViewToolButton->setAutoRaise(true);
    mpIconViewToolButton->setCheckable(true);
    // diagram view tool button
    mpDiagramViewToolButton = new QToolButton;
    mpDiagramViewToolButton->setText(Helper::diagramView);
    mpDiagramViewToolButton->setIcon(ResourceCache::getIcon(":/Resources/icons/modeling.png"));
    mpDiagramViewToolButton->setToolTip(Helper::diagramView);
    mpDiagramViewToolButton->setAutoRaise(true);
    mpDiagramViewToolButton->setCheckable(true);
    // modelica text view tool button
    mpTextViewToolButton = new QToolButton;
    mpTextViewToolButton->setText(Helper::textView);
    mpTextViewToolButton->setIcon(ResourceCache::getIcon(":/Resources/icons/modeltext.svg"));
    mpTextViewToolButton->setToolTip(Helper::textView);
    mpTextViewToolButton->setAutoRaise(true);
    mpTextViewToolButton->setCheckable(true);
    // documentation view tool button
    mpDocumentationViewToolButton = new QToolButton;
    mpDocumentationViewToolButton->setText(Helper::documentationView);
    mpDocumentationViewToolButton->setIcon(ResourceCache::getIcon(":/Resources/icons/info-icon.svg"));
    mpDocumentationViewToolButton->setToolTip(Helper::documentationView);
    mpDocumentationViewToolButton->setAutoRaise(true);
    // view buttons box
    mpViewsButtonGroup = new QButtonGroup(this);
    mpViewsButtonGroup->setExclusive(true);
    mpViewsButtonGroup->addButton(mpDiagramViewToolButton);
    mpViewsButtonGroup->addButton(mpIconViewToolButton);
    mpViewsButtonGroup->addButton(mpTextViewToolButton);
    mpViewsButtonGroup->addButton(mpDocumentationViewToolButton);
    // frame to contain view buttons
    QFrame *pViewButtonsFrame = new QFrame;
    QHBoxLayout *pViewButtonsHorizontalLayout = new QHBoxLayout;
    pViewButtonsHorizontalLayout->setContentsMargins(0, 0, 0, 0);
    pViewButtonsHorizontalLayout->setSpacing(0);
    pViewButtonsFrame->setLayout(pViewButtonsHorizontalLayout);
    // back tool button
    mpBackToolButton = new QToolButton;
    mpBackToolButton->setText(tr("Back"));
    mpBackToolButton->setIcon(ResourceCache::getIcon(":/Resources/icons/previous.svg"));
    mpBackToolButton->setToolTip(tr("Back"));
    mpBackToolButton->setAutoRaise(true);
    mpBackToolButton->setEnabled(false);
    connect(mpBackToolButton, &QToolButton::clicked, this, &ModelWidget::backElement);
    // forward tool button
    mpForwardToolButton = new QToolButton;
    mpForwardToolButton->setText(tr("Forward"));
    mpForwardToolButton->setIcon(ResourceCache::getIcon(":/Resources/icons/next.svg"));
    mpForwardToolButton->setToolTip(tr("Forward"));
    mpForwardToolButton->setAutoRaise(true);
    mpForwardToolButton->setEnabled(false);
    connect(mpForwardToolButton, &QToolButton::clicked, this, &ModelWidget::forwardElement);
    // exit tool button
    mpExitToolButton = new QToolButton;
    mpExitToolButton->setText(tr("Exit"));
    mpExitToolButton->setIcon(ResourceCache::getIcon(":/Resources/icons/delete.svg"));
    mpExitToolButton->setToolTip(tr("Exit Element"));
    mpExitToolButton->setAutoRaise(true);
    mpExitToolButton->setEnabled(false);
    connect(mpExitToolButton, &QToolButton::clicked, this, &ModelWidget::exitElement);
    // description label for element mode
    mpElementModeLabel = new Label;
    // frame to contain element mode buttons
    QHBoxLayout *pElementModeButtonsHorizontalLayout = new QHBoxLayout;
    pElementModeButtonsHorizontalLayout->setContentsMargins(0, 0, 0, 0);
    pElementModeButtonsHorizontalLayout->setSpacing(0);
    pElementModeButtonsHorizontalLayout->addWidget(mpBackToolButton);
    pElementModeButtonsHorizontalLayout->addWidget(mpForwardToolButton);
    pElementModeButtonsHorizontalLayout->addWidget(mpExitToolButton);
    pElementModeButtonsHorizontalLayout->addWidget(mpElementModeLabel);
    QFrame *pElementModeButtonsFrame = new QFrame;
    pElementModeButtonsFrame->setLayout(pElementModeButtonsHorizontalLayout);
    // set Project Status Bar lables
    mpReadOnlyLabel = mpLibraryTreeItem->isReadOnly() ? new Label(Helper::readOnly) : new Label(tr("Writable"));
    mpModelicaTypeLabel = new Label;
    mpViewTypeLabel = new Label;
    mpModelClassPathLabel = new Label(mpLibraryTreeItem->getNameStructure());
    mpModelFilePathLabel = new Label(mpLibraryTreeItem->getFileName());
    mpModelFilePathLabel->setElideMode(Qt::ElideMiddle);
    // documentation view tool button
    mpFileLockToolButton = new QToolButton;
    mpFileLockToolButton->setIcon(ResourceCache::getIcon(mpLibraryTreeItem->isReadOnly() ? ":/Resources/icons/lock.svg" : ":/Resources/icons/unlock.svg"));
    mpFileLockToolButton->setText(mpLibraryTreeItem->isReadOnly() ? tr("Make writable") : tr("File is writable"));
    mpFileLockToolButton->setToolTip(mpFileLockToolButton->text());
    mpFileLockToolButton->setEnabled(mpLibraryTreeItem->isReadOnly() && !mpLibraryTreeItem->isSystemLibrary());
    mpFileLockToolButton->setAutoRaise(true);
    connect(mpFileLockToolButton, &QToolButton::clicked, this, &ModelWidget::makeFileWritAble);
    // create project status bar
    mpModelStatusBar = new QStatusBar;
    mpModelStatusBar->setObjectName("ModelStatusBar");
    mpModelStatusBar->setSizeGripEnabled(false);
    mpModelStatusBar->addPermanentWidget(pViewButtonsFrame, 0);
    // create the main layout
    mpMainLayout = new QVBoxLayout;
    mpMainLayout->setContentsMargins(0, 0, 0, 0);
    mpMainLayout->setSpacing(4);
    mpMainLayout->addWidget(mpModelStatusBar);
    MainWindow *pMainWindow = MainWindow::instance();
    // show hide widgets based on library type
    if (mpLibraryTreeItem->isModelica()) {
      connect(mpIconViewToolButton, &QToolButton::toggled, this, &ModelWidget::showIconView);
      connect(mpDiagramViewToolButton, &QToolButton::toggled, this, &ModelWidget::showDiagramView);
      connect(mpTextViewToolButton, &QToolButton::toggled, this, &ModelWidget::showTextView);
      connect(mpDocumentationViewToolButton, &QToolButton::clicked, this, &ModelWidget::showDocumentationView);
      pViewButtonsHorizontalLayout->addWidget(mpIconViewToolButton);
      pViewButtonsHorizontalLayout->addWidget(mpDiagramViewToolButton);
      pViewButtonsHorizontalLayout->addWidget(mpTextViewToolButton);
      pViewButtonsHorizontalLayout->addWidget(mpDocumentationViewToolButton);
      mpModelStatusBar->addPermanentWidget(pElementModeButtonsFrame);
      mpModelicaTypeLabel->setText(StringHandler::getModelicaClassType(mpLibraryTreeItem->getRestriction()));
      mpViewTypeLabel->setText(StringHandler::getViewType(StringHandler::Diagram));
      // modelica text editor
      mpEditor = new ModelicaEditor(this);
      ModelicaHighlighter *pModelicaTextHighlighter = new ModelicaHighlighter(OptionsDialog::instance()->getModelicaEditorPage(), mpEditor->getPlainTextEdit());
      ModelicaEditor *pModelicaEditor = dynamic_cast<ModelicaEditor*>(mpEditor);
      pModelicaEditor->setPlainText(mpLibraryTreeItem->getClassText(pMainWindow->getLibraryWidget()->getLibraryTreeModel()), false);
      mpEditor->hide(); // set it hidden so that Find/Replace action can get correct value.
      connect(OptionsDialog::instance(), &OptionsDialog::modelicaEditorSettingsChanged, pModelicaTextHighlighter, &ModelicaHighlighter::settingsChanged);
      mpModelStatusBar->addPermanentWidget(mpReadOnlyLabel, 0);
      mpModelStatusBar->addPermanentWidget(mpModelicaTypeLabel, 0);
      mpModelStatusBar->addPermanentWidget(mpViewTypeLabel, 0);
      mpModelStatusBar->addPermanentWidget(mpModelClassPathLabel, 0);
      mpModelStatusBar->addPermanentWidget(mpModelFilePathLabel, 1);
      mpModelStatusBar->addPermanentWidget(mpFileLockToolButton, 0);
      // set layout
      if (MainWindow::instance()->isDebug()) {
        mpMainLayout->addWidget(mpUndoView);
      }
      mpMainLayout->addWidget(mpDiagramGraphicsView, 1);
      mpMainLayout->addWidget(mpIconGraphicsView, 1);
    } else if (mpLibraryTreeItem->isText()) {
      pViewButtonsHorizontalLayout->addWidget(mpTextViewToolButton);
      QFileInfo fileInfo(mpLibraryTreeItem->getFileName());
      if (Utilities::isCFile(fileInfo.suffix())) {
        mpEditor = new CEditor(this);
        CHighlighter *pCHighlighter = new CHighlighter(OptionsDialog::instance()->getCEditorPage(), mpEditor->getPlainTextEdit());
        CEditor *pCEditor = dynamic_cast<CEditor*>(mpEditor);
        pCEditor->setPlainText(mpLibraryTreeItem->getClassText(pMainWindow->getLibraryWidget()->getLibraryTreeModel()));
        mpEditor->hide();
        connect(OptionsDialog::instance(), &OptionsDialog::cEditorSettingsChanged, pCHighlighter, &CHighlighter::settingsChanged);
      } else if (mpLibraryTreeItem->isCRMLFile()) {
        mpEditor = new CRMLEditor(this);
        CRMLHighlighter *pCRMLHighlighter;
        pCRMLHighlighter = new CRMLHighlighter(OptionsDialog::instance()->getCRMLEditorPage(), mpEditor->getPlainTextEdit());
        CRMLEditor *pCRMLEditor = dynamic_cast<CRMLEditor*>(mpEditor);
        pCRMLEditor->setPlainText(mpLibraryTreeItem->getClassText(pMainWindow->getLibraryWidget()->getLibraryTreeModel()));
        mpEditor->hide();
        connect(OptionsDialog::instance(), &OptionsDialog::crmlEditorSettingsChanged, pCRMLHighlighter, &CRMLHighlighter::settingsChanged);
      } else if (mpLibraryTreeItem->isMOSFile()) {
        mpEditor = new MOSEditor(this);
        MOSHighlighter *pMOSHighlighter;
        pMOSHighlighter = new MOSHighlighter(OptionsDialog::instance()->getMOSEditorPage(), mpEditor->getPlainTextEdit());
        MOSEditor *pMOSEditor = dynamic_cast<MOSEditor*>(mpEditor);
        pMOSEditor->setPlainText(mpLibraryTreeItem->getClassText(pMainWindow->getLibraryWidget()->getLibraryTreeModel()));
        mpEditor->hide();
        connect(OptionsDialog::instance(), &OptionsDialog::mosEditorSettingsChanged, pMOSHighlighter, &MOSHighlighter::settingsChanged);
      } else if (Utilities::isModelicaFile(fileInfo.suffix())) {
        mpEditor = new ModelicaFileEditor(this);
        ModelicaHighlighter *pModelicaHighlighter = new ModelicaHighlighter(OptionsDialog::instance()->getModelicaEditorPage(), mpEditor->getPlainTextEdit());
        ModelicaFileEditor *pModelicaFileEditor = dynamic_cast<ModelicaFileEditor*>(mpEditor);
        pModelicaFileEditor->setPlainText(mpLibraryTreeItem->getClassText(pMainWindow->getLibraryWidget()->getLibraryTreeModel()));
        mpEditor->hide();
        connect(OptionsDialog::instance(), &OptionsDialog::modelicaEditorSettingsChanged, pModelicaHighlighter, &ModelicaHighlighter::settingsChanged);
      } else {
        mpEditor = new TextEditor(this);
        TextEditor *pTextEditor = dynamic_cast<TextEditor*>(mpEditor);
        pTextEditor->setPlainText(mpLibraryTreeItem->getClassText(pMainWindow->getLibraryWidget()->getLibraryTreeModel()));
        mpEditor->hide();
      }
      mpModelStatusBar->addPermanentWidget(mpReadOnlyLabel, 0);
      mpModelStatusBar->addPermanentWidget(mpModelFilePathLabel, 1);
      mpModelStatusBar->addPermanentWidget(mpFileLockToolButton, 0);
    } else if (mpLibraryTreeItem->isSSP()) {
      if (mpLibraryTreeItem->isSystemElement() || mpLibraryTreeItem->isComponentElement()) {
        connect(mpIconViewToolButton, &QToolButton::toggled, this, &ModelWidget::showIconView);
        pViewButtonsHorizontalLayout->addWidget(mpIconViewToolButton);
      }
      connect(mpDiagramViewToolButton, &QToolButton::toggled, this, &ModelWidget::showDiagramView);
      pViewButtonsHorizontalLayout->addWidget(mpDiagramViewToolButton);
      // Only the top level OMSimualtor models or systems or components will have the editor.
      if (mpLibraryTreeItem->isTopLevel() || mpLibraryTreeItem->isSystemElement() || mpLibraryTreeItem->isComponentElement()) {
        connect(mpTextViewToolButton, &QToolButton::toggled, this, &ModelWidget::showTextView);
        pViewButtonsHorizontalLayout->addWidget(mpTextViewToolButton);
        // create an editor
        mpEditor = new OMSimulatorEditor(this);
        OMSimulatorEditor *pOMSimulatorEditor = dynamic_cast<OMSimulatorEditor*>(mpEditor);
        pOMSimulatorEditor->setPlainText(mpLibraryTreeItem->getClassText(pMainWindow->getLibraryWidget()->getLibraryTreeModel()), false);
        OMSimulatorHighlighter *pOMSimulatorHighlighter = new OMSimulatorHighlighter(OptionsDialog::instance()->getOMSimulatorEditorPage(), mpEditor->getPlainTextEdit());
        mpEditor->hide(); // set it hidden so that Find/Replace action can get correct value.
        connect(OptionsDialog::instance(), &OptionsDialog::omsimulatorEditorSettingsChanged, pOMSimulatorHighlighter, &OMSimulatorHighlighter::settingsChanged);
      }
      drawOMSModelDiagramElements();
      drawOMSModelConnections();
      mpDiagramGraphicsScene->clearSelection();
      mpModelStatusBar->addPermanentWidget(mpReadOnlyLabel, 0);
      mpModelStatusBar->addPermanentWidget(mpViewTypeLabel, 0);
      mpModelStatusBar->addPermanentWidget(mpModelFilePathLabel, 1);
      mpModelStatusBar->addPermanentWidget(mpFileLockToolButton, 0);
      // set layout
      if (MainWindow::instance()->isDebug() && mpUndoView) {
        mpMainLayout->addWidget(mpUndoView);
      }
      mpMainLayout->addWidget(mpDiagramGraphicsView, 1);
      if (mpLibraryTreeItem->isSystemElement() || mpLibraryTreeItem->isComponentElement()) {
        mpMainLayout->addWidget(mpIconGraphicsView, 1);
      }
    }
    if (mpEditor) {
      connect(mpEditor->getPlainTextEdit()->document(), &QTextDocument::undoAvailable, this, &ModelWidget::handleCanUndoChanged);
      connect(mpEditor->getPlainTextEdit()->document(), &QTextDocument::redoAvailable, this, &ModelWidget::handleCanRedoChanged);
      mpMainLayout->addWidget(mpEditor, 1);
    }
    setLayout(mpMainLayout);
    mCreateModelWidgetComponents = true;
  }
}

/*!
 * \brief ModelWidget::drawOMSModelElement
 * Draws the OMS model element i.e, system, FMU or table.
 */
ShapeAnnotation* ModelWidget::drawOMSModelElement()
{
  const QString iconSource = mpLibraryTreeItem->getOMSModelElement() ? mpLibraryTreeItem->getOMSModelElement()->getGeometry().getIconSource() : QString();
  if (!iconSource.isEmpty()) {
    // Draw bitmap with icon source
    QUrl url(iconSource);
    QFileInfo fileInfo(url.toLocalFile());
    BitmapAnnotation *pBitmapAnnotation = new BitmapAnnotation(fileInfo.absoluteFilePath(), mpIconGraphicsView);
    pBitmapAnnotation->drawCornerItems();
    pBitmapAnnotation->setCornerItemsActiveOrPassive();
    pBitmapAnnotation->applyTransformation();
    mpIconGraphicsView->addShapeToList(pBitmapAnnotation);
    mpIconGraphicsView->addItem(pBitmapAnnotation);
    return pBitmapAnnotation;
  } else {
    // Rectangle shape as base
    RectangleAnnotation *pRectangleAnnotation = new RectangleAnnotation(mpIconGraphicsView);
    if (mpLibraryTreeItem->isSystemElement()) {
      pRectangleAnnotation->setLineColor(QColor(128, 128, 0));
      pRectangleAnnotation->setFillColor(Qt::white);
    } else if (mpLibraryTreeItem->isFMUComponent()) {
      pRectangleAnnotation->setFillColor(Qt::white);
    } else if (mpLibraryTreeItem->isTableComponent()) {
      pRectangleAnnotation->setLinePattern(StringHandler::LineNone);
      if (mpLibraryTreeItem->getSubModelPath().endsWith(".csv")) {
        pRectangleAnnotation->setFillColor(QColor(0, 148, 21));
      } else {
        pRectangleAnnotation->setFillColor(QColor(3, 75, 220));
      }
    }
    pRectangleAnnotation->drawCornerItems();
    pRectangleAnnotation->setCornerItemsActiveOrPassive();
    pRectangleAnnotation->applyTransformation();
    mpIconGraphicsView->addShapeToList(pRectangleAnnotation);
    mpIconGraphicsView->addItem(pRectangleAnnotation);
    // Text for name
    TextAnnotation *pTextAnnotation = new TextAnnotation(mpIconGraphicsView);
    if (mpLibraryTreeItem->isSystemElement() || mpLibraryTreeItem->isFMUComponent()) {
      QVector<QPointF> extents;
      extents << QPointF(-100, 80) << QPointF(100, 40);
      pTextAnnotation->setExtents(extents);
      if (mpLibraryTreeItem->isSystemElement()) {
        pTextAnnotation->setLineColor(QColor(128, 128, 0));
      }
    } else if (mpLibraryTreeItem->isTableComponent()) {
      pTextAnnotation->setLineColor(Qt::white);
    }
    pTextAnnotation->drawCornerItems();
    pTextAnnotation->setCornerItemsActiveOrPassive();
    pTextAnnotation->applyTransformation();
    mpIconGraphicsView->addShapeToList(pTextAnnotation);
    mpIconGraphicsView->addItem(pTextAnnotation);
    // Text for further information
    if (mpLibraryTreeItem->isSystemElement() || mpLibraryTreeItem->isFMUComponent()) {
      TextAnnotation *pInfoTextAnnotation = new TextAnnotation(mpIconGraphicsView);
      QVector<QPointF> extents;
      extents << QPointF(-100, -40) << QPointF(100, -80);
      pInfoTextAnnotation->setExtents(extents);
      if (mpLibraryTreeItem->isSystemElement()) {
        pInfoTextAnnotation->setLineColor(QColor(128, 128, 0));
        pInfoTextAnnotation->setTextString("SYS");
      } else {
        pInfoTextAnnotation->setTextString(QString("%1 %2").arg(mpLibraryTreeItem->getFMUInfo().getFMIKind())
                                            .arg(mpLibraryTreeItem->getFMUInfo().getFMIVersion()));
      }
      pInfoTextAnnotation->drawCornerItems();
      pInfoTextAnnotation->setCornerItemsActiveOrPassive();
      pInfoTextAnnotation->applyTransformation();
      mpIconGraphicsView->addShapeToList(pInfoTextAnnotation);
      mpIconGraphicsView->addItem(pInfoTextAnnotation);
    }
    return pRectangleAnnotation;
  }
}

/*!
 * \brief ModelWidget::addUpdateDeleteOMSSystemIcon
 * Adds, update or delete the OMSimulator element icon.
 * \param iconPath
 */
void ModelWidget::addUpdateDeleteOMSElementIcon(const QString &iconPath)
{
  if (mpLibraryTreeItem && mpLibraryTreeItem->getOMSModelElement()) {
    OMSModel::ElementGeometry elementGeometry = mpLibraryTreeItem->getOMSModelElement()->getGeometry();
    const QString currentIcon = elementGeometry.getIconSource();
    QString commandText = iconPath.isEmpty() ? "Delete" : (currentIcon.isEmpty() ? "Add" : "Update");
    const QString fileURI = iconPath.isEmpty() ? "" : QUrl::fromLocalFile(iconPath).toString();
    elementGeometry.setIconSource(fileURI);
    if (OMSProxy::instance()->setElementGeometry(mpLibraryTreeItem->getNameStructure(), elementGeometry)) {
      mpLibraryTreeItem->getOMSModelElement()->setGeometry(elementGeometry);
      createOMSimulatorUndoCommand(QString("%1 Icon %2").arg(commandText, iconPath));
      updateModelText();
    }
  }
}

/*!
 * \brief ModelWidget::getConnectorElement
 * Finds the Port Element within the Element.
 * \param pConnectorElement
 * \param connectorName
 * \return
 */
Element* ModelWidget::getConnectorElement(Element *pConnectorElement, QString connectorName)
{
  Element *pConnectorElementFound = 0;
  foreach (Element *pElement, pConnectorElement->getElementsList()) {
    if (pElement->getName().compare(connectorName) == 0) {
      pConnectorElementFound = pElement;
      return pConnectorElementFound;
    }
    foreach (Element *pInheritedElement, pElement->getInheritedElementsList()) {
      pConnectorElementFound = getConnectorElement(pInheritedElement, connectorName);
      if (pConnectorElementFound) {
        return pConnectorElementFound;
      }
    }
  }
  /* if port is not found in elements list then look into the inherited elements list. */
  foreach (Element *pInheritedElement, pConnectorElement->getInheritedElementsList()) {
    pConnectorElementFound = getConnectorElement(pInheritedElement, connectorName);
    if (pConnectorElementFound) {
      return pConnectorElementFound;
    }
  }
  return pConnectorElementFound;
}

/*!
 * \brief ModelWidget::clearGraphicsViews
 * Removes everything from GraphicsViews.
 */
void ModelWidget::clearGraphicsViews()
{
  /* remove everything from the icon view */
  if (mpIconGraphicsView) {
    mpIconGraphicsView->clearGraphicsView();
  }
  /* remove everything from the diagram view */
  if (mpDiagramGraphicsView) {
    mpDiagramGraphicsView->clearGraphicsView();
  }
}

/*!
 * \brief ModelWidget::clearGraphicsViewsExceptOutOfSceneItems
 * Removes everything from GrphicsViews except for out of scene items.
 */
void ModelWidget::clearGraphicsViewsExceptOutOfSceneItems()
{
  /* remove everything from the icon view */
  if (mpIconGraphicsView) {
    mpIconGraphicsView->clearGraphicsViewsExceptOutOfSceneItems();
  }
  /* remove everything from the diagram view */
  if (mpDiagramGraphicsView) {
    mpDiagramGraphicsView->clearGraphicsViewsExceptOutOfSceneItems();
  }
}

/*!
 * \brief ModelWidget::reDrawModelWidget
 * Redraws the ModelWidget.
 */
void ModelWidget::reDrawModelWidget()
{
  QApplication::setOverrideCursor(Qt::WaitCursor);
  clearGraphicsViews();
  /* get model components, connection and shapes. */
  if (getLibraryTreeItem()->isSSP()) {
    MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->updateLibraryTreeItem(mpLibraryTreeItem);
    // get the submodels and connections
    drawOMSModelIconElements();
    drawOMSModelDiagramElements();
    drawOMSModelConnections();
  } else {
    // reset the CoordinateSystem
    if (mpIconGraphicsView) {
      mpIconGraphicsView->resetCoordinateSystem();
    }
    if (mpDiagramGraphicsView) {
      mpDiagramGraphicsView->resetCoordinateSystem();
    }
    if (mDiagramViewLoaded) {
      loadModelInstance(false, ModelInfo());
    } else {
      loadModelInstance(true, ModelInfo());
    }
    reDrawModelWidgetHelper();
    // clear the undo stack
    mpUndoStack->clear();
  }
  QApplication::restoreOverrideCursor();
}

/*!
 * \brief ModelWidget::reDrawModelWidget
 * Redraws the ModelWidget with a new ModelInfo.
 * \param modelInfo
 */
void ModelWidget::reDrawModelWidget(const ModelInfo &modelInfo)
{
  QApplication::setOverrideCursor(Qt::WaitCursor);
  // Remove all elements from the scene
  mpIconGraphicsView->removeElementsFromScene();
  mpDiagramGraphicsView->removeElementsFromScene();
  mpDiagramGraphicsView->removeConnectionsFromScene();
  mpDiagramGraphicsView->removeTransitionsFromScene();
  mpDiagramGraphicsView->removeInitialStatesFromScene();
  // We only remove the inherited stuff and redraw it. The class shapes, connections and elements are updated.
  mpIconGraphicsView->removeInheritedClassShapes();
  mpIconGraphicsView->removeInheritedClassConnections();
  mpIconGraphicsView->removeInheritedClassTransitions();
  mpIconGraphicsView->removeInheritedClassInitialStates();
  mpIconGraphicsView->removeInheritedClassElements();
  mpDiagramGraphicsView->removeInheritedClassShapes();
  mpDiagramGraphicsView->removeInheritedClassConnections();
  mpDiagramGraphicsView->removeInheritedClassTransitions();
  mpDiagramGraphicsView->removeInheritedClassInitialStates();
  mpDiagramGraphicsView->removeInheritedClassElements();
  /* get model components, connection and shapes. */
  // Draw icon view
  // reset the CoordinateSystem
  if (mpIconGraphicsView) {
    mpIconGraphicsView->resetCoordinateSystem();
  }
  if (mpDiagramGraphicsView) {
    mpDiagramGraphicsView->resetCoordinateSystem();
  }
  // reset if we are inside element mode
  if (isElementMode()) {
    clearGraphicsViewsExceptOutOfSceneItems();
    mModelInstanceList.clear();
    mLibraryTreeItemList.clear();
    mModelInstancesPos = -1;
    mpElementModeLabel->setText("");
    mpIconGraphicsView->setShapesList(mPreservedIconShapesList);
    mPreservedIconShapesList.clear();
    mpDiagramGraphicsView->setShapesList(mPreservedDiagramShapesList);
    mPreservedDiagramShapesList.clear();
    setComponentModified(false);
    updateElementModeButtons();
  }
  loadModelInstance(false, modelInfo);
  reDrawModelWidgetHelper();
  QApplication::restoreOverrideCursor();
}

/*!
 * \brief ModelWidget::validateText
 * Validates the text of the editor.
 * \param pLibraryTreeItem
 * \return Returns true if validation is successful otherwise return false.
 */
bool ModelWidget::validateText(LibraryTreeItem **pLibraryTreeItem)
{
  if (ModelicaEditor *pModelicaEditor = dynamic_cast<ModelicaEditor*>(mpEditor)) {
    return pModelicaEditor->validateText(pLibraryTreeItem);
  } else if (OMSimulatorEditor *pOMSimulatorEditor = dynamic_cast<OMSimulatorEditor*>(mpEditor)) {
    return pOMSimulatorEditor->validateText();
  } else {
    return true;
  }
}

/*!
 * \brief ModelWidget::modelicaEditorTextChanged
 * Called when Modelica text has been changed by user manually.\n
 * Updates the LibraryTreeItem and ModelWidget with new changes.
 * \param pLibraryTreeItem
 * \return
 * \sa ModelicaEditor::getClassNames()
 */
bool ModelWidget::modelicaEditorTextChanged(LibraryTreeItem **pLibraryTreeItem)
{
  QString errorString;
  ModelicaEditor *pModelicaEditor = dynamic_cast<ModelicaEditor*>(mpEditor);
  QStringList classNames = pModelicaEditor->getClassNames(&errorString);
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
  QString modelicaText = pModelicaEditor->getPlainText();
  QString stringToLoad;
  LibraryTreeItem *pParentLibraryTreeItem = pLibraryTreeModel->getContainingFileParentLibraryTreeItem(mpLibraryTreeItem);
  if (pParentLibraryTreeItem != mpLibraryTreeItem) {
    stringToLoad = mpLibraryTreeItem->getClassTextBefore() + StringHandler::trimmedEnd(modelicaText) + "\n" + mpLibraryTreeItem->getClassTextAfter();
  } else {
    stringToLoad = modelicaText;
  }
  if (classNames.size() == 0) {
    /* if the error is occured in P.M and package is saved in one file.
     * then update the package contents with new invalid code because we open P when user clicks on the error message.
     */
    if (mpLibraryTreeItem->isInPackageOneFile()) {
      if (!pParentLibraryTreeItem->getModelWidget()) {
        pLibraryTreeModel->showModelWidget(pParentLibraryTreeItem, false);
      }
      pParentLibraryTreeItem->getModelWidget()->createModelWidgetComponents();
      pParentLibraryTreeItem->setClassText(stringToLoad);
    }
    if (!errorString.isEmpty()) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, errorString, Helper::syntaxKind, Helper::errorLevel));
    }
    return false;
  }
  /* if no errors are found with the Modelica Text then load it in OMC */
  QString className = classNames.at(0);
  LibraryTreeItem *pLibraryTreeItemForLoadString = pParentLibraryTreeItem != mpLibraryTreeItem ? pParentLibraryTreeItem : mpLibraryTreeItem;
  /* if the model is not saved in a file and is only loaded in the interactive environment.
   * Then we need to change the filename here since user might have changed the class name.
   * So a model M might have been changed to N so we should update its file name to N as well.
   */
  QString fileName = pLibraryTreeItemForLoadString->getFileName();
  if (!pLibraryTreeItemForLoadString->isFilePathValid()) {
    fileName = className;
  }

  QString name = StringHandler::getLastWordAfterDot(className);
  bool deleteClass = true;
  if (mpLibraryTreeItem->getRestriction() == StringHandler::Package
      && mpLibraryTreeItem->isSaveFolderStructure()
      && className.compare(mpLibraryTreeItem->getNameStructure()) != 0) {
    QList<QString> classes = pOMCProxy->renameClass(mpLibraryTreeItem->getNameStructure(), name);
    if (classes.isEmpty()) {
      qDebug() << "Failed to rename the class.";
      return false;
    }
    deleteClass = false;
    fileName = classes.first();
    mpLibraryTreeItem->updateChildrenNameStructureAndSourceFileName(fileName);
  }

  // only use OMCProxy::loadString merge when LibraryTreeItem::SaveFolderStructure i.e., package.mo
  if (!pOMCProxy->loadString(stringToLoad, fileName, Helper::utf8, pLibraryTreeItemForLoadString->isSaveFolderStructure())) {
    return false;
  }
  /* if user has changed the class contents then refresh it. */
  if (className.compare(mpLibraryTreeItem->getNameStructure()) == 0) {
    mpLibraryTreeItem->updateClassInformation();
    reDrawModelWidget();
    mpLibraryTreeItem->setClassText(modelicaText);
    if (mpLibraryTreeItem->isInPackageOneFile()) {
      pParentLibraryTreeItem->setClassText(stringToLoad);
      updateModelText();
    } else {
      MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->emitModelStateChanged(mpLibraryTreeItem->getNameStructure(), false);
    }
    // update child classes
    pLibraryTreeModel->updateChildClasses(mpLibraryTreeItem);
  } else {
    /* if user has changed the class name then delete this class.
     * Update the LibraryTreeItem with new class name and then refresh it.
     */
    int row = mpLibraryTreeItem->row();
    /* if a class inside a package one file is renamed then it is already deleted by calling loadString using the whole package contents
     * so we tell unloadLibraryTreeItem to don't try deleteClass since it will only produce error
     */
    disconnect(MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel(), &LibraryTreeModel::modelStateChanged, this, &ModelWidget::updateModelIfDependsOn);
    // set this to null before calling unloadLibraryTreeItem to this ModelWidget is not deleted.
    mpLibraryTreeItem->setModelWidget(0);
    const QString nameStructure = mpLibraryTreeItem->getNameStructure();
    LibraryTreeItem *pParentLibraryTreeItem = mpLibraryTreeItem->parent();
    LibraryTreeItem::SaveContentsType saveContentsType =  mpLibraryTreeItem->getSaveContentsType();
    pLibraryTreeModel->unloadLibraryTreeItem(mpLibraryTreeItem, !mpLibraryTreeItem->isInPackageOneFile() && deleteClass);
    MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->emitModelStateChanged(nameStructure, false);
    LibraryTreeItem *pNewLibraryTreeItem = pLibraryTreeModel->createLibraryTreeItem(name, pParentLibraryTreeItem, false, false, true, row);
    setWindowTitle(pNewLibraryTreeItem->getName() + (pNewLibraryTreeItem->isSaved() ? "" : "*"));
    setModelClassPathLabel(pNewLibraryTreeItem->getNameStructure());
    pNewLibraryTreeItem->setSaveContentsType(saveContentsType);
    // make the new created LibraryTreeItem selected
    QModelIndex modelIndex = pLibraryTreeModel->libraryTreeItemIndex(pNewLibraryTreeItem);
    LibraryTreeProxyModel *pLibraryTreeProxyModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeProxyModel();
    QModelIndex proxyIndex = pLibraryTreeProxyModel->mapFromSource(modelIndex);
    LibraryTreeView *pLibraryTreeView = MainWindow::instance()->getLibraryWidget()->getLibraryTreeView();
    pLibraryTreeView->selectionModel()->clearSelection();
    pLibraryTreeView->selectionModel()->select(proxyIndex, QItemSelectionModel::Select);
    // update class text
    pNewLibraryTreeItem->setModelWidget(this);
    pNewLibraryTreeItem->setClassText(modelicaText);
    setLibraryTreeItem(pNewLibraryTreeItem);
    setModelFilePathLabel(pNewLibraryTreeItem->getFileName());
    reDrawModelWidget();
    if (pNewLibraryTreeItem->isInPackageOneFile()) {
      pNewLibraryTreeItem->setClassText(stringToLoad);
      updateModelText();
    }
    pLibraryTreeModel->showModelWidget(pNewLibraryTreeItem);
    *pLibraryTreeItem = pNewLibraryTreeItem;
  }
  return true;
}

/*!
 * \brief ModelWidget::omsimulatorEditorTextChanged
 * Called when OMSimulatorEditor text has been changed by user manually.\n
 * Updates the LibraryTreeItem and ModelWidget with new changes.
 * \return
 */
bool ModelWidget::omsimulatorEditorTextChanged()
{
  QString newCref, newRootCref;
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  if (mpLibraryTreeItem->isTopLevel()) {
    if (OMSProxy::instance()->importSnapshot(mpLibraryTreeItem->getNameStructure(), mpEditor->getPlainTextEdit()->toPlainText(), newCref, newRootCref)) {
      pLibraryTreeModel->renameOMSimulatorModel(mpLibraryTreeItem, newCref);
      createOMSimulatorUndoCommand("Text edited", true, false, mpLibraryTreeItem->getNameStructure(), newCref);
      return true;
    }
  } else {
    LibraryTreeItem *pModelLibraryTreeItem = LibraryTreeModel::getTopLevelLibraryTreeItem(mpLibraryTreeItem);
    if (pModelLibraryTreeItem && OMSProxy::instance()->importSnapshot(pModelLibraryTreeItem->getNameStructure(), mpEditor->getPlainTextEdit()->toPlainText(), newCref, newRootCref)) {
      // newCref     = new model name  (e.g. "test")
      // newRootCref = new root-system name from Python (e.g. "Root1" if renamed)
      // For a direct child of the model (root system), newRootCref is authoritative.
      // For deeper nesting fall back to the old relative suffix; the safety fallback in
      // reLoadOMSimulatorModel will handle the widget correctly even if the name changed.
      pLibraryTreeModel->renameOMSimulatorModel(pModelLibraryTreeItem, newCref);
      QString newEditedCref;
      if (mpLibraryTreeItem->parent() == pModelLibraryTreeItem && !newRootCref.isEmpty()) {
        newEditedCref = newCref + "." + newRootCref;
      } else {
        const QString editedSuffix = mpLibraryTreeItem->getNameStructure().mid(pModelLibraryTreeItem->getNameStructure().length() + 1);
        newEditedCref = newCref + (editedSuffix.isEmpty() ? "" : "." + editedSuffix);
      }
      createOMSimulatorUndoCommand("Text edited", true, false, mpLibraryTreeItem->getNameStructure(), newEditedCref);
      return true;
    }
  }
  return false;
}

/*!
 * \brief ModelWidget::clearSelection
 * Clears the selection Icon and Diagram layers.
 */
void ModelWidget::clearSelection()
{
  if (mpIconGraphicsView) {
    mpIconGraphicsView->clearSelection();
  }
  if (mpDiagramGraphicsView) {
    mpDiagramGraphicsView->clearSelection();
  }
}

/*!
 * \brief ModelWidget::updateClassAnnotationIfNeeded
 * Updates the class annotation for both icon and diagram views if needed.
 */
void ModelWidget::updateClassAnnotationIfNeeded()
{
  if (mpLibraryTreeItem->isModelica()) {
    if (mpIconGraphicsView && mpIconGraphicsView->isAddClassAnnotationNeeded()) {
      mpIconGraphicsView->addClassAnnotation();
      mpIconGraphicsView->setAddClassAnnotationNeeded(false);
    }
    if (mpDiagramGraphicsView && mpDiagramGraphicsView->isAddClassAnnotationNeeded()) {
      mpDiagramGraphicsView->addClassAnnotation();
      mpDiagramGraphicsView->setAddClassAnnotationNeeded(false);
    }
  }
}

/*!
 * \brief ModelWidget::updateModelText
 * Updates the Text of the class.
 */
void ModelWidget::updateModelText()
{
  // Don't allow updating the child LibraryTreeItems of OMS model
  if (mpLibraryTreeItem->isSSP()) {
    LibraryTreeItem *pModelLibraryTreeItem = LibraryTreeModel::getTopLevelLibraryTreeItem(mpLibraryTreeItem);
    if (pModelLibraryTreeItem->getModelWidget()) {
      pModelLibraryTreeItem->getModelWidget()->setWindowTitle(QString("%1*").arg(pModelLibraryTreeItem->getName()));
      if (pModelLibraryTreeItem->getModelWidget()->isLoadedWidgetComponents()) {
        pModelLibraryTreeItem->getModelWidget()->setModelFilePathLabel(pModelLibraryTreeItem->getFileName());
      }
    }
    if (pModelLibraryTreeItem != mpLibraryTreeItem) {
      setWindowTitle(QString("%1*").arg(mpLibraryTreeItem->getName()));
      setModelFilePathLabel(mpLibraryTreeItem->getFileName());
    }
  } else {
    setWindowTitle(QString("%1*").arg(mpLibraryTreeItem->getName()));
    mUpdateModelTimer.start();
    callHandleCollidingConnectionsIfNeeded();
    // announce the change.
    MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->emitModelStateChanged(mpLibraryTreeItem->getNameStructure(), false);
    // Update Element Browser
    MainWindow::instance()->getElementWidget()->getElementTreeModel()->addElements(mpModelInstance);
    MainWindow::instance()->getElementWidget()->selectDeselectElementItem("", false);
  }
}

/*!
 * \brief ModelWidget::callHandleCollidingConnectionsIfNeeded
 * Calls GraphicsView::handleCollidingConnections if needed.
 */
void ModelWidget::callHandleCollidingConnectionsIfNeeded()
{
  if (mpLibraryTreeItem->isModelica() && mpDiagramGraphicsView && isHandleCollidingConnectionsNeeded()) {
    mpDiagramGraphicsView->handleCollidingConnections();
    setHandleCollidingConnectionsNeeded(false);
  }
}

/*!
 * \brief ModelWidget::updateUndoRedoActions
 * Enables/disables the Undo/Redo actions based on the stack situation.
 */
void ModelWidget::updateUndoRedoActions()
{
  if (mpIconGraphicsView && mpIconGraphicsView->isVisible()) {
    MainWindow::instance()->getUndoAction()->setEnabled(mpUndoStack->canUndo());
    MainWindow::instance()->getRedoAction()->setEnabled(mpUndoStack->canRedo());
  } else if (mpDiagramGraphicsView && mpDiagramGraphicsView->isVisible()) {
    MainWindow::instance()->getUndoAction()->setEnabled(mpUndoStack->canUndo());
    MainWindow::instance()->getRedoAction()->setEnabled(mpUndoStack->canRedo());
  } else if (mpEditor && mpEditor->isVisible()) {
    MainWindow::instance()->getUndoAction()->setEnabled(mpEditor->getPlainTextEdit()->document()->isUndoAvailable());
    MainWindow::instance()->getRedoAction()->setEnabled(mpEditor->getPlainTextEdit()->document()->isRedoAvailable());
  } else {
    MainWindow::instance()->getUndoAction()->setEnabled(false);
    MainWindow::instance()->getRedoAction()->setEnabled(false);
  }
}

/*!
 * \brief ModelWidget::beginMacro
 * Tells the undo stack to consider all coming commands as one.\n
 * Also tells the text editor to mark all changes as one.
 * \param text
 */
void ModelWidget::beginMacro(const QString &text)
{
  mpUndoStack->beginMacro(text);
  if (mpEditor) {
    QTextCursor textCursor = mpEditor->getPlainTextEdit()->textCursor();
    textCursor.beginEditBlock();
  }
}

/*!
 * \brief ModelWidget::endMacro
 * Tells the undo stack and text editor that the batch editing is finished.
 */
void ModelWidget::endMacro()
{
  if (mpLibraryTreeItem->isSSP()) {
    createOMSimulatorUndoCommand("");
  }
  mpUndoStack->endMacro();
  if (mpEditor) {
    mpEditor->setForceSetPlainText(true);
    QTextCursor textCursor = mpEditor->getPlainTextEdit()->textCursor();
    textCursor.endEditBlock();
    mpEditor->setForceSetPlainText(false);
  }
}

/*!
 * \brief ModelWidget::updateViewButtonsBasedOnAccess
 * Update the view buttons i.e., icon, diagram and text based on the Access annotation.
 */
void ModelWidget::updateViewButtonsBasedOnAccess()
{
  if (mCreateModelWidgetComponents) {
    LibraryTreeItem::Access access = mpLibraryTreeItem->getAccess();
    // We enable diagram view so we can see public components same as we did in GraphicsView::drawElements(). See #15263.
    switch (access) {
      case LibraryTreeItem::icon:
        mpDiagramViewToolButton->setEnabled(true);
        mpDiagramViewToolButton->setChecked(true);
        mpTextViewToolButton->setEnabled(false);
        mpDocumentationViewToolButton->setEnabled(false);
        break;
      case LibraryTreeItem::documentation:
        mpDiagramViewToolButton->setEnabled(true);
        mpDiagramViewToolButton->setChecked(true);
        mpTextViewToolButton->setEnabled(false);
        mpDocumentationViewToolButton->setEnabled(true);
        break;
      case LibraryTreeItem::diagram:
        if (mpTextViewToolButton->isChecked()) {
          mpDiagramViewToolButton->setChecked(true);
        }
        mpTextViewToolButton->setEnabled(false);
        mpDocumentationViewToolButton->setEnabled(true);
        break;
      case LibraryTreeItem::nonPackageText:
      case LibraryTreeItem::nonPackageDuplicate:
        if (mpLibraryTreeItem->getRestriction() == StringHandler::Package) {
          if (mpTextViewToolButton->isChecked()) {
            mpDiagramViewToolButton->setChecked(true);
          }
          mpTextViewToolButton->setEnabled(false);
        } else {
          mpDiagramViewToolButton->setEnabled(true);
          mpTextViewToolButton->setEnabled(true);
        }
        mpDocumentationViewToolButton->setEnabled(true);
        break;
      default:
        mpDiagramViewToolButton->setEnabled(true);
        mpTextViewToolButton->setEnabled(true);
        mpDocumentationViewToolButton->setEnabled(true);
        break;
    }
  }
}

const QString modelicaBlocksInterfacesRealInput = "Modelica.Blocks.Interfaces.RealInput";
const QString modelicaBlocksInterfacesRealOutput = "Modelica.Blocks.Interfaces.RealOutput";

void walkMe(ModelInstance::Model *model, QStringList &inputVariables, QStringList &outputVariables, QStringList &parameters, QStringList &auxVariables)
{
  if (model == NULL) return;

  for (ModelInstance::Element *element : model->getElements())
    if (element->isComponent()) {
      QString causality = element->getDirectionPrefix();
      QString variability = element->getVariability();
      const bool classNameIsReal = element->getType().compare(QStringLiteral("Real")) == 0;
      QString ty = element->getType();
      QString qn = element->getQualifiedName();
      // printf("C: %s %s %s %s\n", causality.toUtf8().constData(), variability.toUtf8().constData(), ty.toUtf8().constData(), qn.toUtf8().constData());
      if (causality.compare(QStringLiteral("input")) == 0) {
        if (classNameIsReal || ty.compare(modelicaBlocksInterfacesRealInput) == 0) {
          inputVariables.append(qn);
        }
      } else if (causality.compare(QStringLiteral("output")) == 0) {
        if (classNameIsReal || ty.compare(modelicaBlocksInterfacesRealOutput) == 0) {
          outputVariables.append(qn);
        }
      } else if(classNameIsReal && variability.compare(QStringLiteral("parameter")) == 0) {
        parameters.append(element->getQualifiedName());
      } else if (classNameIsReal) { /* Otherwise we are dealing with an auxiliarly variable */
        auxVariables.append(qn);
      }
      walkMe(element->getModel(), inputVariables, outputVariables, parameters, auxVariables);
    } else if (element->isExtend()) {
      walkMe(element->getModel(), inputVariables, outputVariables, parameters, auxVariables);
    }
}

/*!
 * \brief ModelWidget::toOMSensData
 * Creates a list of QVariant containing the model information needed by OMSens.
 * Currently only works for REAL types (OMSens currently have similar limitations)
 * \return
 */
QList<QVariant> ModelWidget::toOMSensData()
{
  QList<QVariant> omSensData;
  if (!mpDiagramGraphicsView) {
    return omSensData;
  }

  QStringList inputVariables;
  QStringList outputVariables;
  QStringList parameters;
  QStringList auxVariables;

  walkMe(getModelInstance(), inputVariables, outputVariables, parameters, auxVariables);
  // OMSens loads the file, so use the file of the library and not of the class.
  LibraryTreeItem *pTopLevelLibraryTreeItem = LibraryTreeModel::getTopLevelLibraryTreeItem(mpLibraryTreeItem);
  omSensData << inputVariables << outputVariables << auxVariables << parameters << pTopLevelLibraryTreeItem->getFileName() << mpLibraryTreeItem->getNameStructure();
  return omSensData;
}

/*!
 * \brief ModelWidget::createOMSimulatorUndoCommand
 * Creates OMSimulatorUndoCommand and pushes it to the undo stack.
 * \param commandText
 * \param doSnapShot
 * \param switchToEdited
 */
void ModelWidget::createOMSimulatorUndoCommand(const QString &commandText, const bool doSnapShot, const bool switchToEdited, const QString oldEditedCref, const QString newEditedCref)
{
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  LibraryTreeItem *pModelLibraryTreeItem = LibraryTreeModel::getTopLevelLibraryTreeItem(mpLibraryTreeItem);
  if (!pModelLibraryTreeItem->getModelWidget()) {
    pLibraryTreeModel->showModelWidget(pModelLibraryTreeItem, false);
  }
  QString oldSnapshot = pModelLibraryTreeItem->getClassText(pLibraryTreeModel);
  QString newSnapshot;
  OMSProxy::instance()->exportSnapshot(pModelLibraryTreeItem->getNameStructure(), newSnapshot);
  mpUndoStack->push(new OMSimulatorUndoCommand(pModelLibraryTreeItem->getNameStructure(), oldSnapshot, newSnapshot, mpLibraryTreeItem->getNameStructure(),
                                               doSnapShot, switchToEdited, oldEditedCref, newEditedCref, "OMSimulator " + commandText));
}

/*!
 * \brief ModelWidget::createOMSimulatorRenameModelUndoCommand
 * Creates OMSimulatorUndoCommand and pushes it to the undo stack.
 * Used only for renaming of models.
 * \param commandText
 * \param cref
 * \param newCref
 */
void ModelWidget::createOMSimulatorRenameModelUndoCommand(const QString &commandText, const QString &cref, const QString &newCref)
{
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  LibraryTreeItem *pModelLibraryTreeItem = LibraryTreeModel::getTopLevelLibraryTreeItem(mpLibraryTreeItem);
  if (!pModelLibraryTreeItem->getModelWidget()) {
    pLibraryTreeModel->showModelWidget(pModelLibraryTreeItem, false);
  }
  QString oldSnapshot = pModelLibraryTreeItem->getClassText(pLibraryTreeModel);
  if (OMSProxy::instance()->rename(cref, newCref)) {
    pLibraryTreeModel->renameOMSimulatorModel(pModelLibraryTreeItem, newCref);
    QString newSnapshot;
    OMSProxy::instance()->exportSnapshot(newCref, newSnapshot);
    mpUndoStack->push(new OMSimulatorUndoCommand(newCref, oldSnapshot, newSnapshot, mpLibraryTreeItem->getNameStructure(), true, true, "", "", "OMSimulator " + commandText));
  }
}

/*!
 * \brief ModelWidget::processPendingModelUpdate
 * Updates the model immediately if the update model timer is running.
 * Useful in cases like save and when switching to text view.
 */
void ModelWidget::processPendingModelUpdate()
{
  if (mUpdateModelTimer.isActive()) {
    mUpdateModelTimer.stop();
    updateModel();
  }
}

/*!
 * \brief ModelWidget::updateModelIfDependsOn
 * Updates the model if it depends on modelName.\n
 * Slot activated when modelStateChanged SIGNAL of LibraryTreeModel is raised.
 * \param modelName
 * \param unload
 */
void ModelWidget::updateModelIfDependsOn(const QString &modelName, bool unload)
{
  if (mDiagramViewLoaded && dependsOnModel(modelName, unload)) {
    // if this is the current ModelWidget then update it directly otherwise mark it for update
    if (this == mpModelWidgetContainer->getCurrentModelWidget()) {
      setRequiresUpdate(false);
      // if the update is called because of loading a library then postpone the update
      if (MainWindow::instance()->getLibraryWidget()->isLoadingLibraries() || MainWindow::instance()->getLibraryWidget()->isCreatingAutoLoadedLibrary()) {
        MainWindow::instance()->getLibraryWidget()->addModelToUpdate(mpLibraryTreeItem->getNameStructure());
      } else {
        reDrawModelWidget(createModelInfo());
      }
    } else {
      setRequiresUpdate(true);
    }
  }
}

/*!
 * \brief ModelWidget::createModelInfo
 * Creates the ModelInfo object.
 * \return
 */
ModelInfo ModelWidget::createModelInfo() const
{
  ModelInfo modelInfo;
  modelInfo.mName = mpLibraryTreeItem->getNameStructure();
  if (mpIconGraphicsView) {
    modelInfo.mIconElementsList = mpIconGraphicsView->getElementsList();
  }
  if (mpDiagramGraphicsView) {
    modelInfo.mDiagramElementsList = mpDiagramGraphicsView->getElementsList();
    modelInfo.mConnectionsList = mpDiagramGraphicsView->getConnectionsList();
    modelInfo.mTransitionsList = mpDiagramGraphicsView->getTransitionsList();
    modelInfo.mInitialStatesList = mpDiagramGraphicsView->getInitialStatesList();
  }

  return modelInfo;
}

/*!
 * \brief ModelWidget::showElement
 * Opens the element represented by passed ModelInstance in editing mode.
 * \param pModelInstance
 * \param addToList
 */
void ModelWidget::showElement(ModelInstance::Model *pModelInstance, bool addToList)
{
  QApplication::setOverrideCursor(Qt::WaitCursor);
  if (mModelInstancesPos < 0) {
    mpRootModelInstance = mpModelInstance;
    mpRootLibraryTreeItem = mpLibraryTreeItem;
    mPreservedIconShapesList = mpIconGraphicsView->getShapesList();
    mPreservedDiagramShapesList = mpDiagramGraphicsView->getShapesList();
    mModelInfo = createModelInfo();
  }

  // Remove all elements from the scene
  mpIconGraphicsView->removeShapesFromScene();
  mpIconGraphicsView->removeElementsFromScene();
  mpDiagramGraphicsView->removeShapesFromScene();
  mpDiagramGraphicsView->removeElementsFromScene();
  mpDiagramGraphicsView->removeConnectionsFromScene();
  mpDiagramGraphicsView->removeTransitionsFromScene();
  mpDiagramGraphicsView->removeInitialStatesFromScene();
  // We only remove the inherited stuff and redraw it. The class shapes, connections and elements are updated.
  mpIconGraphicsView->removeInheritedClassShapes();
  mpIconGraphicsView->removeInheritedClassElements();
  mpIconGraphicsView->removeInheritedClassConnections();
  mpIconGraphicsView->removeInheritedClassTransitions();
  mpIconGraphicsView->removeInheritedClassInitialStates();
  mpDiagramGraphicsView->removeInheritedClassShapes();
  mpDiagramGraphicsView->removeInheritedClassConnections();
  mpDiagramGraphicsView->removeInheritedClassTransitions();
  mpDiagramGraphicsView->removeInheritedClassInitialStates();
  mpDiagramGraphicsView->removeInheritedClassElements();
  // reset the CoordinateSystem
  mpIconGraphicsView->resetCoordinateSystem();
  mpDiagramGraphicsView->resetCoordinateSystem();

  if (addToList) {
    while (mModelInstanceList.count() > (mModelInstancesPos+1)) {
      mModelInstanceList.removeLast();
      mLibraryTreeItemList.removeLast();
    }
    mModelInstanceList.append(pModelInstance);
    // find correct LibraryTreeItem for ModelInstance.
    QString name = pModelInstance->getReplaceable() ? pModelInstance->getNameIfReplaceable() : pModelInstance->getName();
    LibraryTreeItem *pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(name);
    if (!pLibraryTreeItem) {
      MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, "Could not find the LibraryTreeItem for model " + name +
                                                            ". This is a fatal error. Please report a bug.", Helper::scriptingKind, Helper::errorLevel));
      exitElement();
      return;
    }
    mLibraryTreeItemList.append(pLibraryTreeItem);
    mpLibraryTreeItem = pLibraryTreeItem;
    mModelInstancesPos++;
  } else {
    mpLibraryTreeItem = mLibraryTreeItemList.at(mModelInstancesPos);
  }
  mpModelInstance = pModelInstance;
  mpElementModeLabel->setText(tr("Showing element <b>%1</b> in <b>%2</b>").arg(mpModelInstance->getParentElement()->getQualifiedName(), mpRootModelInstance->getName()));
  drawModel(ModelInfo());
  updateViewButtonsBasedOnAccess();
  updateElementModeButtons();
  // update the coordinate system according to new values
  mpIconGraphicsView->resetZoom();
  mpDiagramGraphicsView->resetZoom();
  QApplication::restoreOverrideCursor();
}

/*!
 * \brief ModelWidget::selectDeselectElement
 * Select/Deselect the element in the GraphicsView.
 * \param name
 * \param selected
 */
void ModelWidget::selectDeselectElement(const QString &name, bool selected)
{
  if (mpDiagramGraphicsView) {
    Element *pDiagramElement = mpDiagramGraphicsView->getElementObjectFromQualifiedName(name);
    if (pDiagramElement) {
      pDiagramElement->setIgnoreSelection(true);
      pDiagramElement->setSelected(selected);
      pDiagramElement->setIgnoreSelection(false);
      if (mpIconGraphicsView && pDiagramElement->isConnector()) {
        Element *pIconElement = mpIconGraphicsView->getElementObjectFromQualifiedName(name);
        pIconElement->setIgnoreSelection(true);
        pIconElement->setSelected(selected);
        pIconElement->setIgnoreSelection(false);
      }
    }
  }
}

/*!
 * \brief ModelWidget::navigateToClass
 * Lookup the class and open it.
 * \param className
 */
void ModelWidget::navigateToClass(const QString &className)
{
  LibraryWidget *pLibraryWidget = MainWindow::instance()->getLibraryWidget();
  LibraryTreeItem *pLibraryTreeItem = nullptr;
  // first see if we find any relative class
  const QString parentClassName = StringHandler::removeLastWordAfterDot(mpLibraryTreeItem->getNameStructure());
  pLibraryTreeItem = pLibraryWidget->getLibraryTreeModel()->findLibraryTreeItem(parentClassName % "." % className);
  if (pLibraryTreeItem) {
    pLibraryWidget->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem);
  } else {
    // relative class not found.
    bool classFound = false;
    if (mpModelInstance) {
      auto imports = mpModelInstance->getImports();
      foreach (auto import, imports) {
        if (className.compare(import.getShortName()) == 0) {
          pLibraryTreeItem = pLibraryWidget->getLibraryTreeModel()->findLibraryTreeItem(import.getPath());
        } else {
          const QString importPath = StringHandler::removeLastWordAfterDot(import.getPath());
          pLibraryTreeItem = pLibraryWidget->getLibraryTreeModel()->findLibraryTreeItem(importPath % "." % className);
        }
        // check if we found the class in imports
        if (pLibraryTreeItem) {
          classFound = true;
          break;
        }
      }
    }
    // if class is not found in imports then see if the class is fully qualified path.
    if (!classFound) {
      pLibraryTreeItem = pLibraryWidget->getLibraryTreeModel()->findLibraryTreeItem(className);
    }
    // if class is found then open it.
    if (pLibraryTreeItem) {
      pLibraryWidget->getLibraryTreeModel()->showModelWidget(pLibraryTreeItem);
    }
  }
}

/*!
 * \brief ModelWidget::getParameterDisplayString
 * Gets the parameter display string and removes the type prefix if exists.
 * \param parameterName
 * \return
 */
QPair<QString, bool> ModelWidget::getParameterDisplayString(QString parameterName)
{
  QPair<QString, bool> displayString("", false);
  QString typeName;

  if (mpModelInstance) {
    displayString = mpModelInstance->getVariableValue(StringHandler::makeVariableParts(parameterName));
    typeName = mpModelInstance->getVariableType(StringHandler::makeVariableParts(parameterName));
  }
  if (displayString.second) {
    StringHandler::removeTypePrefix(displayString.first, typeName);
  }

  return displayString;
}

/*!
 * \brief ModelWidget::getParameterModifierValue
 * Gets the parameter modifier value.
 * \param parameterName
 * \param modifier
 * \return
 */
QPair<QString, bool> ModelWidget::getParameterModifierValue(const QString &parameterName, const QString &modifier)
{
  QPair<QString, bool> modifierValue("", false);
  if (mpModelInstance) {
    modifierValue = ModelInstance::Element::getModifierValueFromInheritedType(mpModelInstance, QStringList() << parameterName << modifier);
  }
  return qMakePair(StringHandler::removeFirstLastQuotes(modifierValue.first), modifierValue.second);
}

/*!
 * \brief ModelWidget::createUndoStack
 * Creates the undo stack.
 */
void ModelWidget::createUndoStack()
{
  /* Undo stack for model
   * For OMSimulator models only the top level model has the undo stack.
   * Nested systems and components use the same undo stack.
   */
  if (mpLibraryTreeItem && !mpLibraryTreeItem->isTopLevel() && mpLibraryTreeItem->isSSP()) {
    LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
    LibraryTreeItem *pModelLibraryTreeItem = LibraryTreeModel::getTopLevelLibraryTreeItem(mpLibraryTreeItem);
    if (pModelLibraryTreeItem) {
      if (pModelLibraryTreeItem->getModelWidget()) {
        mpUndoStack = pModelLibraryTreeItem->getModelWidget()->getUndoStack();
      } else {
        pLibraryTreeModel->showModelWidget(pModelLibraryTreeItem, false);
        mpUndoStack = pModelLibraryTreeItem->getModelWidget()->getUndoStack();
      }
    } else {
      assert(mpUndoStack);
    }
  } else {
    mpUndoStack = new UndoStack(this);
    connect(mpUndoStack, &QUndoStack::canUndoChanged, this, &ModelWidget::handleCanUndoChanged);
    connect(mpUndoStack, &QUndoStack::canRedoChanged, this, &ModelWidget::handleCanRedoChanged);
  }
  // items moved, rotated or resized by keys, dialogs, undo or redo
  connect(mpUndoStack, &QUndoStack::indexChanged, this, &ModelWidget::updatePositionLabel);
  if (MainWindow::instance()->isDebug()) {
    mpUndoView = new QUndoView(mpUndoStack);
  }
}

/*!
 * \brief ModelWidget::handleCanUndoRedoChanged
 * Enables/disables the Edit menu Undo/Redo action depending on the stack situation.
 */
void ModelWidget::handleCanUndoRedoChanged()
{
  if (mpLibraryTreeItem->isSSP()) {
    ModelWidget *pModelWidget = mpModelWidgetContainer->getCurrentModelWidget();
    if (pModelWidget) {
      pModelWidget->updateUndoRedoActions();
    }
  } else {
    updateUndoRedoActions();
  }
}

/*!
 * \brief ModelWidget::drawOMSModelIconElements
 * Draws the OMSimulator elements for icon view.
 */
void ModelWidget::drawOMSModelIconElements()
{
  if (mpLibraryTreeItem->isTopLevel()) {
    return;
  } else if (mpLibraryTreeItem->isSystemElement() || mpLibraryTreeItem->isComponentElement() || mpLibraryTreeItem->isTableComponent()) {
    drawOMSModelElement();
    // draw connectors
    for (int i = 0 ; i < mpLibraryTreeItem->childrenSize() ; i++) {
      LibraryTreeItem *pChildLibraryTreeItem = mpLibraryTreeItem->childAt(i);

      if (pChildLibraryTreeItem->getOMSModelConnector()
          && (pChildLibraryTreeItem->getOMSModelConnector()->isInput()
              || pChildLibraryTreeItem->getOMSModelConnector()->isOutput())) {

        double x = 0.5;
        double y = 0.5;

        // set the connector geometry
        x = pChildLibraryTreeItem->getOMSModelConnector()->getGeometry().getX();
        y = pChildLibraryTreeItem->getOMSModelConnector()->getGeometry().getY();

        QString annotation = QString("Placement(true,%1,%2,-10.0,-10.0,10.0,10.0,0,%1,%2,-10.0,-10.0,10.0,10.0,)")
                             .arg(Utilities::mapToCoordinateSystem(x, 0, 1, -100, 100))
                             .arg(Utilities::mapToCoordinateSystem(y, 0, 1, -100, 100));

        drawOMSElement(pChildLibraryTreeItem, annotation);
      }
    }
  }
}

/*!
 * \brief ModelWidget::drawOMSModelDiagramElements
 * Draws the OMSimulator elements for diagram view.
 */
void ModelWidget::drawOMSModelDiagramElements()
{
  if (mpLibraryTreeItem->isTopLevel() || mpLibraryTreeItem->isSystemElement()) {
    for (int i = 0 ; i < mpLibraryTreeItem->childrenSize() ; i++) {
      LibraryTreeItem *pChildLibraryTreeItem = mpLibraryTreeItem->childAt(i);

      if (pChildLibraryTreeItem->getOMSModelElement()) {
        const OMSModel::ElementGeometry &elementGeometry = pChildLibraryTreeItem->getOMSModelElement()->getGeometry();
        double x1 = elementGeometry.getX1();
        double y1 = elementGeometry.getY1();
        double x2 = elementGeometry.getX2();
        double y2 = elementGeometry.getY2();

        double width = x2 - x1;
        double height = y2 - y1;

        // check zero width
        if (qFuzzyCompare(width, 0.0)) {
          x1 = -10.0;
          x2 = 10.0;
        }
        // check zero height
        if (qFuzzyCompare(height, 0.0)) {
          y1 = -10.0;
          y2 = 10.0;
        }
        // origin
        double origX = (x1 + x2) / 2;
        double origY = (y1 + y2) / 2;
        // horizontal position
        x1 = x1 - origX;
        x2 = x2 - origX;
        // vertical position
        y1 = y1 - origY;
        y2 = y2 - origY;

        if (!pChildLibraryTreeItem->getModelWidget()) {
          MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->showModelWidget(pChildLibraryTreeItem, false);
        }

        QString annotation = QString("Placement(true,%1,%2,%3,%4,%5,%6,%7,-,-,-,-,-,-,)")
            .arg(origX).arg(origY)
            .arg(x1).arg(y1)
            .arg(x2).arg(y2)
            .arg(elementGeometry.getRotation());

        if (pChildLibraryTreeItem->isSystemElement() || pChildLibraryTreeItem->isComponentElement() || pChildLibraryTreeItem->isTableComponent()) {
          drawOMSElement(pChildLibraryTreeItem, annotation);
        }
      }
    }
  }
}

/*!
 * \brief ModelWidget::drawOMSElement
 * Draws the OMSimulator element.
 * \param pLibraryTreeItem
 * \param annotation
 */
void ModelWidget::drawOMSElement(LibraryTreeItem *pLibraryTreeItem, const QString &annotation)
{
  // add the connector element to icon view
  if (pLibraryTreeItem->getOMSModelConnector()
        && (pLibraryTreeItem->getOMSModelConnector()->isInput()
            || pLibraryTreeItem->getOMSModelConnector()->isOutput())) {

    Element *pIconComponent = new Element(pLibraryTreeItem->getName(), pLibraryTreeItem, annotation, QPointF(0, 0), mpIconGraphicsView);
    mpIconGraphicsView->addElementItem(pIconComponent);
    mpIconGraphicsView->addElementToList(pIconComponent);
  }
  // add the element to diagram view
  Element *pDiagramComponent = new Element(pLibraryTreeItem->getName(), pLibraryTreeItem, annotation, QPointF(0, 0), mpDiagramGraphicsView);
  mpDiagramGraphicsView->addElementItem(pDiagramComponent);
  mpDiagramGraphicsView->addElementToList(pDiagramComponent);
}

/*!
 * \brief ModelWidget::drawOMSModelConnections
 * Gets the OMSimulator model connections and draws them.
 */
void ModelWidget::drawOMSModelConnections()
{
  if (!mpLibraryTreeItem->isSystemElement() || !mpLibraryTreeItem->getOMSModelElement()) {
    return;
  }

  MessagesWidget *pMessagesWidget = MessagesWidget::instance();
  const QVector<OMSModel::Connection*> &connections = mpLibraryTreeItem->getOMSModelElement()->getConnections();

  for (const OMSModel::Connection *pConnection : connections) {
    if (!pConnection) {
      continue;
    }

    // get start component
    QStringList startConnectionList = StringHandler::makeVariableParts(pConnection->getConnectorA());
    if (startConnectionList.size() < 1) {
      continue;
    }

    Element *pStartComponent = mpDiagramGraphicsView->getElementObject(startConnectionList.at(0));
    if (!pStartComponent) {
      pMessagesWidget->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                 GUIMessages::getMessage(GUIMessages::UNABLE_FIND_COMPONENT_IN_CONNECTION)
                                                 .arg(startConnectionList.at(0), pConnection->getConnectorA()),
                                                 Helper::scriptingKind, Helper::errorLevel));
      continue;
    }

    Element *pStartConnectorComponent = 0;
    if (startConnectionList.size() > 1) {
      QString startConnectorName = StringHandler::removeFirstWordBeforeDot(pConnection->getConnectorA());
      pStartConnectorComponent = getConnectorElement(pStartComponent, startConnectorName);
      if (!pStartConnectorComponent) {
        pMessagesWidget->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                   GUIMessages::getMessage(GUIMessages::UNABLE_FIND_COMPONENT_IN_CONNECTION)
                                                   .arg(startConnectorName, pConnection->getConnectorA()),
                                                   Helper::scriptingKind, Helper::errorLevel));
        continue;
      }
    } else {
      pStartConnectorComponent = pStartComponent;
    }

    // get end component
    QStringList endConnectionList = StringHandler::makeVariableParts(pConnection->getConnectorB());
    if (endConnectionList.size() < 1) {
      continue;
    }

    Element *pEndComponent = mpDiagramGraphicsView->getElementObject(endConnectionList.at(0));
    if (!pEndComponent) {
      pMessagesWidget->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                 GUIMessages::getMessage(GUIMessages::UNABLE_FIND_COMPONENT_IN_CONNECTION)
                                                 .arg(endConnectionList.at(0), pConnection->getConnectorB()),
                                                 Helper::scriptingKind, Helper::errorLevel));
      continue;
    }

    Element *pEndConnectorComponent = 0;
    if (endConnectionList.size() > 1) {
      QString endConnectorName = StringHandler::removeFirstWordBeforeDot(pConnection->getConnectorB());
      pEndConnectorComponent = getConnectorElement(pEndComponent, endConnectorName);
      if (!pEndConnectorComponent) {
        pMessagesWidget->addGUIMessage(MessageItem(MessageItem::Modelica,
                                                   GUIMessages::getMessage(GUIMessages::UNABLE_FIND_COMPONENT_IN_CONNECTION)
                                                   .arg(endConnectorName, pConnection->getConnectorB()),
                                                   Helper::scriptingKind, Helper::errorLevel));
        continue;
      }
    } else {
      pEndConnectorComponent = pEndComponent;
    }

    // default connection annotation
    QString annotation = QString("{Line(true,{0.0,0.0},0,%1,{0,0,0},LinePattern.Solid,0.25,{Arrow.None,Arrow.None},3,Smooth.None)}");
    QString point = QString("{%1,%2}");
    QStringList points;

    const OMSModel::ConnectionGeometry &geometry = pConnection->getGeometry();

    for (int i = 0; i < geometry.getPointsSize(); ++i) {
      points.append(point.arg(geometry.getPointsX().at(i)).arg(geometry.getPointsY().at(i)));
    }

    QPointF startPoint = mpDiagramGraphicsView->roundPoint(
        pStartConnectorComponent->mapToScene(pStartConnectorComponent->boundingRect().center()));
    points.prepend(point.arg(startPoint.x()).arg(startPoint.y()));

    QPointF endPoint = mpDiagramGraphicsView->roundPoint(
        pEndConnectorComponent->mapToScene(pEndConnectorComponent->boundingRect().center()));
    points.append(point.arg(endPoint.x()).arg(endPoint.y()));

    QString pointsString = QString("{%1}").arg(points.join(","));
    QStringList shapesList = StringHandler::getStrings(
        StringHandler::removeFirstLastCurlBrackets(QString(annotation).arg(pointsString)));

    QString lineShape = "";
    foreach (QString shape, shapesList) {
      if (shape.startsWith("Line")) {
        lineShape = shape.mid(QString("Line").length());
        lineShape = StringHandler::removeFirstLastParentheses(lineShape);
        break;
      }
    }

    LineAnnotation *pConnectionLineAnnotation =
        new LineAnnotation(lineShape, pStartConnectorComponent, pEndConnectorComponent, mpDiagramGraphicsView);

    pConnectionLineAnnotation->setStartElementName(
        pStartConnectorComponent->getLibraryTreeItem()
          ? pStartConnectorComponent->getLibraryTreeItem()->getNameStructure()
          : "");

    pConnectionLineAnnotation->setEndElementName(
        pEndConnectorComponent->getLibraryTreeItem()
          ? pEndConnectorComponent->getLibraryTreeItem()->getNameStructure()
          : "");

    mpDiagramGraphicsView->addConnectionToView(pConnectionLineAnnotation, false);
  }

  mpDiagramGraphicsView->handleCollidingConnections();
}

/*!
 * \brief ModelWidget::dependsOnModel
 * Checks if modelName exists in dependsOnModel list
 * \param modelName
 * \param unload - true if unloading the model
 * \return
 */
bool ModelWidget::dependsOnModel(const QString &modelName, bool unload)
{
  foreach (QString model, mDependsOnModelsList) {
    // when unloading the model we only check if the depends model starts with otherwise we check for exact match
    if (unload) {
      if (model.startsWith(modelName)) {
        return true;
      }
    } else if ((model.compare(modelName) == 0)) {
      return true;
    }
  }
  return false;
}

/*!
 * \brief ModelWidget::updateElementModeButtons
 * Enables/disables the back, forward and exit buttons.
 */
void ModelWidget::updateElementModeButtons()
{
  // back button
  if (mModelInstancesPos > 0) {
    mpBackToolButton->setDisabled(false);
  } else {
    mpBackToolButton->setDisabled(true);
  }
  // forward button
  if (mModelInstanceList.count() == (mModelInstancesPos + 1)) {
    mpForwardToolButton->setDisabled(true);
  } else {
    mpForwardToolButton->setDisabled(false);
  }
  // exit button
  if (mModelInstancesPos > -1) {
    mpExitToolButton->setDisabled(false);
  } else {
    mpExitToolButton->setDisabled(true);
  }
}

/*!
 * \brief ModelWidget::reDrawModelWidgetHelper
 * Helper function to reDrawModelWidget.
 */
void ModelWidget::reDrawModelWidgetHelper()
{
  // invalidate the simulation options
  mpLibraryTreeItem->mSimulationOptions.setIsValid(false);
  mpLibraryTreeItem->mSimulationOptions.setDataReconciliationInitialized(false);
  // update the icon
  mpLibraryTreeItem->handleIconUpdated();
  // if documentation view is visible and this model is the current active model then update it
  ModelWidget *pModelWidget = mpModelWidgetContainer->getCurrentModelWidget();
  if (pModelWidget && pModelWidget == this && MainWindow::instance()->getDocumentationDockWidget()->isVisible()) {
    MainWindow::instance()->getDocumentationWidget()->showDocumentation(getLibraryTreeItem());
  }
  // Update Element Browser
  if (pModelWidget && pModelWidget->getLibraryTreeItem()) {
    MainWindow::instance()->getElementWidget()->getElementTreeModel()->addElements(pModelWidget->getModelInstance());
    MainWindow::instance()->getElementWidget()->selectDeselectElementItem("", false);
  }
  updateViewButtonsBasedOnAccess();
}

/*!
 * \brief ModelWidget::showIconView
 * \param checked
 * Slot activated when mpIconViewToolButton toggled SIGNAL is raised. Shows the icon view.
 */
void ModelWidget::showIconView(bool checked)
{
  // validate the modelica text before switching to icon view
  if (checked) {
    if (!validateText(&mpLibraryTreeItem)) {
      mpTextViewToolButton->setChecked(true);
      return;
    }
  }
  QMdiSubWindow *pSubWindow = mpModelWidgetContainer->getCurrentMdiSubWindow();
  if (pSubWindow) {
    pSubWindow->setWindowIcon(ResourceCache::getIcon(":/Resources/icons/model.svg"));
  }
  mpIconGraphicsView->setFocus(Qt::ActiveWindowFocusReason);
  if (!checked || (checked && mpIconGraphicsView->isVisible())) {
    return;
  }
  NavigationManager::instance()->recordNavigationPoint(this, StringHandler::Icon);
  mpViewTypeLabel->setText(StringHandler::getViewType(StringHandler::Icon));
  mpDiagramGraphicsView->hide();
  if (mpEditor) {
    mpEditor->hide();
  }
  mpIconGraphicsView->show();
  mpIconGraphicsView->setFocus();
  mpModelWidgetContainer->setPreviousViewType(StringHandler::Icon);
  mpModelWidgetContainer->currentModelWidgetChanged(mpModelWidgetContainer->getCurrentMdiSubWindow());
}

/*!
 * \brief ModelWidget::showDiagramView
 * \param checked
 * Slot activated when mpDiagramViewToolButton toggled SIGNAL is raised. Shows the diagram view.
 */
void ModelWidget::showDiagramView(bool checked)
{
  // validate the modelica text before switching to diagram view
  if (checked) {
    if (!validateText(&mpLibraryTreeItem)) {
      mpTextViewToolButton->setChecked(true);
      return;
    }
  }
  QMdiSubWindow *pSubWindow = mpModelWidgetContainer->getCurrentMdiSubWindow();
  if (pSubWindow) {
    pSubWindow->setWindowIcon(ResourceCache::getIcon(":/Resources/icons/modeling.png"));
  }
  mpDiagramGraphicsView->setFocus(Qt::ActiveWindowFocusReason);
  if (!checked || (checked && mpDiagramGraphicsView->isVisible())) {
    return;
  }
  NavigationManager::instance()->recordNavigationPoint(this, StringHandler::Diagram);
  mpViewTypeLabel->setText(StringHandler::getViewType(StringHandler::Diagram));
  if (mpIconGraphicsView) {
    mpIconGraphicsView->hide();
  }
  if (mpEditor) {
    mpEditor->hide();
  }
  mpDiagramGraphicsView->show();
  mpDiagramGraphicsView->setFocus();
  mpModelWidgetContainer->setPreviousViewType(StringHandler::Diagram);
  mpModelWidgetContainer->currentModelWidgetChanged(mpModelWidgetContainer->getCurrentMdiSubWindow());
}

/*!
 * \brief ModelWidget::showTextView
 * \param checked
 * Slot activated when mpTextViewToolButton toggled SIGNAL is raised. Shows the text view.
 */
void ModelWidget::showTextView(bool checked)
{
  if (!checked || (checked && mpEditor->isVisible())) {
    return;
  }
  NavigationManager::instance()->recordNavigationPoint(this, StringHandler::ModelicaText);
  processPendingModelUpdate();
  if (QMdiSubWindow *pSubWindow = mpModelWidgetContainer->getCurrentMdiSubWindow()) {
    pSubWindow->setWindowIcon(ResourceCache::getIcon(":/Resources/icons/modeltext.svg"));
  }
  mpViewTypeLabel->setText(StringHandler::getViewType(StringHandler::ModelicaText));
  if (mpIconGraphicsView) {
    mpIconGraphicsView->hide();
  }
  mpDiagramGraphicsView->hide();
  if (mpEditor) {
    mpEditor->show();
    mpEditor->getPlainTextEdit()->setFocus(Qt::ActiveWindowFocusReason);
    mpEditor->getPlainTextEdit()->updateCursorPosition();
  }
  mpModelWidgetContainer->setPreviousViewType(StringHandler::ModelicaText);
  mpModelWidgetContainer->currentModelWidgetChanged(mpModelWidgetContainer->getCurrentMdiSubWindow());
}

/*!
 * \brief ModelWidget::backElement
 * Slot activated when mpBackToolButton clicked SIGNAL is raised.
 * Moves back in element mode.
 */
void ModelWidget::backElement()
{
  if (mModelInstancesPos > 0) {
    mModelInstancesPos--;
    showElement(mModelInstanceList.at(mModelInstancesPos), false);
  }
  updateElementModeButtons();
}

/*!
 * \brief ModelWidget::forwardElement
 * Slot activated when mpForwardToolButton clicked SIGNAL is raised.
 * Moves forward in element mode.
 */
void ModelWidget::forwardElement()
{
  if ((mModelInstancesPos + 1) < mModelInstanceList.count()) {
    mModelInstancesPos++;
    showElement(mModelInstanceList.at(mModelInstancesPos), false);
  }
  updateElementModeButtons();
}

/*!
 * \brief ModelWidget::exitElement
 * Slot activated when mpExitToolButton clicked SIGNAL is raised.
 * Exits the element mode.
 */
void ModelWidget::exitElement()
{
  /* Clear GraphicsViews except out of scene items
   * The out of scene items are the original model elements that will be restored.
   */
  clearGraphicsViewsExceptOutOfSceneItems();
  // call clearGraphicsViewsExceptOutOfSceneItems before resetting the model instances list so the icon update signal can be ignored.
  mModelInstanceList.clear();
  mLibraryTreeItemList.clear();
  mModelInstancesPos = -1;
  mpElementModeLabel->setText("");
  // reset the CoordinateSystem
  mpIconGraphicsView->resetCoordinateSystem();
  mpDiagramGraphicsView->resetCoordinateSystem();
  mpModelInstance = mpRootModelInstance;
  mpLibraryTreeItem = mpRootLibraryTreeItem;
  mpIconGraphicsView->setShapesList(mPreservedIconShapesList);
  mPreservedIconShapesList.clear();
  mpDiagramGraphicsView->setShapesList(mPreservedDiagramShapesList);
  mPreservedDiagramShapesList.clear();
  if (isComponentModified()) {
    /* We use the same model info as it doesn't matter in case of element mode.
     * The element mode only allows changing the parameters.
     */
    mpUndoStack->push(new OMCUndoCommand(mpLibraryTreeItem, mModelInfo, mModelInfo, QString("Model modified in element mode")));
    updateModelText();
  } else {
    setRestoringModel(true);
    drawModel(mModelInfo);
    setRestoringModel(false);
  }
  setComponentModified(false);
  updateViewButtonsBasedOnAccess();
  updateElementModeButtons();
  // update the coordinate system according to new values
  mpIconGraphicsView->resetZoom();
  mpDiagramGraphicsView->resetZoom();
}

/*!
 * \brief ModelWidget::updateModel
 * Slot activated when mUpdateModelTimer timeout SIGNAL is raised.
 */
void ModelWidget::updateModel()
{
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  pLibraryTreeModel->updateLibraryTreeItemClassText(mpLibraryTreeItem);
}

void ModelWidget::makeFileWritAble()
{
  const QString &fileName = mpLibraryTreeItem->getFileName();
  const bool permsOk = QFile::setPermissions(fileName, QFile::permissions(fileName) | QFile::WriteUser);
  if (!permsOk)
    QMessageBox::warning(this, tr("Cannot Set Permissions"),  tr("Cannot set permissions to writable."));
  else
  {
    mpLibraryTreeItem->setReadOnly(false);
    mpFileLockToolButton->setText(tr("File is writable"));
    mpFileLockToolButton->setIcon(ResourceCache::getIcon(":/Resources/icons/unlock.svg"));
    mpFileLockToolButton->setEnabled(false);
    mpFileLockToolButton->setToolTip(mpFileLockToolButton->text());
  }
}

void ModelWidget::showDocumentationView()
{
  // validate the modelica text before switching to documentation view
  if (!validateText(&mpLibraryTreeItem)) {
    mpTextViewToolButton->setChecked(true);
    return;
  }
  MainWindow::instance()->getDocumentationWidget()->showDocumentation(getLibraryTreeItem());
  bool state = MainWindow::instance()->getDocumentationDockWidget()->blockSignals(true);
  MainWindow::instance()->getDocumentationDockWidget()->show();
  MainWindow::instance()->getDocumentationDockWidget()->blockSignals(state);
}

/*!
 * \brief ModelWidget::handleCanUndoChanged
 * Enables/disables the Edit menu Undo action depending on the stack situation.
 * \param canUndo
 */
void ModelWidget::handleCanUndoChanged(bool canUndo)
{
  Q_UNUSED(canUndo);
  handleCanUndoRedoChanged();
}

/*!
 * \brief ModelWidget::handleCanRedoChanged
 * Enables/disables the Edit menu Redo action depending on the stack situation.
 * \param canRedo
 */
void ModelWidget::handleCanRedoChanged(bool canRedo)
{
  Q_UNUSED(canRedo);
  handleCanUndoRedoChanged();
}

/*!
 * \brief ModelWidget::updatePositionLabel
 * Updates the position label in the status bar if this ModelWidget is shown.
 */
void ModelWidget::updatePositionLabel()
{
  if (mpModelWidgetContainer->getCurrentModelWidget() == this) {
    mpModelWidgetContainer->updatePositionLabel(this);
  }
}

void ModelWidget::closeEvent(QCloseEvent *event)
{
  Q_UNUSED(event);
  QMdiSubWindow *pMdiSubWindow = mpModelWidgetContainer->getMdiSubWindow(this);
  if (pMdiSubWindow) {
    mpModelWidgetContainer->removeSubWindow(this);
  }
}

/*!
 * \brief addCloseActionsToSubWindowSystemMenu
 * Adds the "Close All Windows" and "Close All Windows But This" actions to QMdiSubWindow system menu.
 */
void addCloseActionsToSubWindowSystemMenu(QMdiSubWindow *pMdiSubWindow)
{
  /* ticket:3295 Add the "Close All Windows" and "Close All Windows But This" to system menu. */
  QMenu *pMenu = pMdiSubWindow->systemMenu();
  pMenu->addAction(MainWindow::instance()->getCloseAllWindowsAction());
  pMenu->addAction(MainWindow::instance()->getCloseAllWindowsButThisAction());
}

ModelWidgetContainer::ModelWidgetContainer(QWidget *pParent)
  : QMdiArea(pParent), mPreviousViewType(StringHandler::NoView), mShowGridLines(true)
{
  setHorizontalScrollBarPolicy(Qt::ScrollBarAsNeeded);
  setVerticalScrollBarPolicy(Qt::ScrollBarAsNeeded);
  setActivationOrder(QMdiArea::ActivationHistoryOrder);
  setDocumentMode(true);
  setTabsClosable(true);
  setTabsMovable(true);
  if (OptionsDialog::instance()->getGraphicalViewsPage()->getModelingViewMode().compare(Helper::subWindow) == 0) {
    MainWindow::switchToWindowMode(this);
  } else {
    MainWindow::switchToTabbedMode(this);
  }
  // create a Model Swicther Dialog
  mpModelSwitcherDialog = new QDialog(this, Qt::Popup);
  mpRecentModelsList = new QListWidget(this);
  mpRecentModelsList->setItemDelegate(new ItemDelegate(mpRecentModelsList));
  mpRecentModelsList->setTextElideMode(Qt::ElideMiddle);
  mpRecentModelsList->setViewMode(QListView::ListMode);
  mpRecentModelsList->setMovement(QListView::Static);
  connect(mpRecentModelsList, &QListWidget::itemClicked, this, &ModelWidgetContainer::openRecentModelWidget);
  QGridLayout *pModelSwitcherLayout = new QGridLayout;
  pModelSwitcherLayout->setContentsMargins(0, 0, 0, 0);
  pModelSwitcherLayout->addWidget(mpRecentModelsList, 0, 0);
  mpModelSwitcherDialog->setLayout(pModelSwitcherLayout);
  mpLastActiveSubWindow = 0;
  // install QApplication event filter to handle the ctrl+tab and ctrl+shift+tab
  QApplication::instance()->installEventFilter(this);
  connect(this, &QMdiArea::subWindowActivated, this, &ModelWidgetContainer::currentModelWidgetChanged);
  connect(this, &QMdiArea::subWindowActivated, MainWindow::instance(), &MainWindow::updateModelSwitcherMenu);
  // add actions
  connect(MainWindow::instance()->getSaveAction(), &QAction::triggered, this, &ModelWidgetContainer::saveModelWidget);
  connect(MainWindow::instance()->getSaveAsAction(), &QAction::triggered, this, &ModelWidgetContainer::saveAsModelWidget);
  connect(MainWindow::instance()->getSaveTotalAction(), &QAction::triggered, this, &ModelWidgetContainer::saveTotalModelWidget);
  connect(MainWindow::instance()->getPrintModelAction(), &QAction::triggered, this, &ModelWidgetContainer::printModel);
  connect(MainWindow::instance()->getFitToDiagramAction(), &QAction::triggered, this, &ModelWidgetContainer::fitToDiagram);
  connect(MainWindow::instance()->getAddSystemAction(), &QAction::triggered, this, &ModelWidgetContainer::addSystem);
  connect(MainWindow::instance()->getAddOrEditIconAction(), &QAction::triggered, this, &ModelWidgetContainer::addOrEditIcon);
  connect(MainWindow::instance()->getDeleteIconAction(), &QAction::triggered, this, &ModelWidgetContainer::deleteIcon);
  connect(MainWindow::instance()->getAddConnectorAction(), &QAction::triggered, this, &ModelWidgetContainer::addConnector);
  connect(MainWindow::instance()->getAddSubModelAction(), &QAction::triggered, this, &ModelWidgetContainer::addSubModel);
}

void ModelWidgetContainer::addModelWidget(ModelWidget *pModelWidget, bool checkPreferedView)
{
  bool hasModelWidget = false;
  QList<QMdiSubWindow*> subWindowsList = subWindowList(QMdiArea::ActivationHistoryOrder);
  for (int i = subWindowsList.size() - 1 ; i >= 0 ; i--) {
    ModelWidget *pSubModelWidget = qobject_cast<ModelWidget*>(subWindowsList.at(i)->widget());
    if (pSubModelWidget == pModelWidget) {
      if (pModelWidget->getLibraryTreeItem()->isModelica()) {
        pModelWidget->loadDiagramViewNAPI();
      }
      pModelWidget->createModelWidgetComponents();
      pModelWidget->show();
      setActiveSubWindow(subWindowsList.at(i));
      hasModelWidget = true;
      break;
    }
  }
  if (!hasModelWidget) {
    int subWindowsSize = subWindowsList.size();
    QMdiSubWindow *pSubWindow = addSubWindow(pModelWidget);
    addCloseActionsToSubWindowSystemMenu(pSubWindow);
    pSubWindow->setWindowIcon(ResourceCache::getIcon(":/Resources/icons/modeling.png"));
    if (pModelWidget->getLibraryTreeItem()->isModelica()) {
      pModelWidget->loadDiagramViewNAPI();
    }
    pModelWidget->createModelWidgetComponents();
    pModelWidget->show();
    if (subWindowsSize == 0 || MainWindow::instance()->isPlottingPerspectiveActive()) {
      pModelWidget->setWindowState(Qt::WindowMaximized);
    }
    setActiveSubWindow(pSubWindow);
    if (pModelWidget->getLibraryTreeItem()->isSSP()) {
      pModelWidget->getDiagramViewToolButton()->setChecked(true);
    }
  }
  if (pModelWidget->getLibraryTreeItem()->isText()) {
    pModelWidget->getTextViewToolButton()->setChecked(true);
    if (!pModelWidget->getEditor()->isVisible()) {
      pModelWidget->getEditor()->show();
    }
    pModelWidget->getEditor()->getPlainTextEdit()->setFocus(Qt::ActiveWindowFocusReason);
  }

  if (!checkPreferedView || !pModelWidget->getLibraryTreeItem()->isModelica()) {
    pModelWidget->updateViewButtonsBasedOnAccess();
    return;
  }
  // get the preferred view to display
  QString preferredView = pModelWidget->getLibraryTreeItem()->mClassInformation.preferredView;
  if (!preferredView.isEmpty()) {
    if (preferredView.compare("text") == 0) {
      pModelWidget->getTextViewToolButton()->setChecked(true);
    } else {
      pModelWidget->getDiagramViewToolButton()->setChecked(true);
    }
  } else if (pModelWidget->getModelWidgetContainer()->getPreviousViewType() != StringHandler::NoView) {
    loadPreviousViewType(pModelWidget);
  } else {
    QString defaultView = OptionsDialog::instance()->getGraphicalViewsPage()->getDefaultView();
    if (defaultView.compare(Helper::iconViewForSettings) == 0) {
      pModelWidget->getIconViewToolButton()->setChecked(true);
    } else if (defaultView.compare(Helper::textViewForSettings) == 0) {
      pModelWidget->getTextViewToolButton()->setChecked(true);
    } else {
      pModelWidget->getDiagramViewToolButton()->setChecked(true);
    }
  }
  pModelWidget->updateViewButtonsBasedOnAccess();
}

/*!
 * \brief ModelWidgetContainer::getCurrentModelWidget
 * Returns the current ModelWidget.
 * \return
 */
ModelWidget* ModelWidgetContainer::getCurrentModelWidget()
{
  if (subWindowList(QMdiArea::ActivationHistoryOrder).size() == 0) {
    return 0;
  } else {
    return qobject_cast<ModelWidget*>(subWindowList(QMdiArea::ActivationHistoryOrder).last()->widget());
  }
}

/*!
 * \brief ModelWidgetContainer::updatePositionLabel
 * Shows the cursor position of the text view or the last mouse position of the icon or diagram view in the status bar.
 * Clears the position if no model is shown.
 * \param pModelWidget
 */
void ModelWidgetContainer::updatePositionLabel(ModelWidget *pModelWidget)
{
  if (pModelWidget && MainWindow::instance()->isModelingPerspectiveActive()) {
    if (pModelWidget->getTextViewToolButton()->isChecked() && pModelWidget->getEditor()) {
      pModelWidget->getEditor()->getPlainTextEdit()->updatePositionLabel();
      return;
    } else if (pModelWidget->getIconViewToolButton()->isChecked() && pModelWidget->getIconGraphicsView()) {
      pModelWidget->getIconGraphicsView()->updatePositionLabel();
      return;
    } else if (pModelWidget->getDiagramViewToolButton()->isChecked() && pModelWidget->getDiagramGraphicsView()) {
      pModelWidget->getDiagramGraphicsView()->updatePositionLabel();
      return;
    }
  }
  MainWindow::instance()->getPositionLabel()->clear();
}

/*!
 * \brief ModelWidgetContainer::getModelWidget
 * Returns the ModelWidget for className or NULL if not found.
 */
ModelWidget* ModelWidgetContainer::getModelWidget(const QString& className)
{
  foreach (QMdiSubWindow *pSubWindow, subWindowList()) {
    ModelWidget *pModelWidget = qobject_cast<ModelWidget*>(pSubWindow->widget());
    if (className == pModelWidget->getLibraryTreeItem()->getNameStructure()) {
      return pModelWidget;
    }
  }
  return NULL;
}

/*!
 * \brief ModelWidgetContainer::getCurrentMdiSubWindow
 * Returns the current QMdiSubWindow.
 * \return
 */
QMdiSubWindow* ModelWidgetContainer::getCurrentMdiSubWindow()
{
  if (subWindowList(QMdiArea::ActivationHistoryOrder).size() == 0) {
    return 0;
  } else {
    return subWindowList(QMdiArea::ActivationHistoryOrder).last();
  }
}

/*!
 * \brief ModelWidgetContainer::getMdiSubWindow
 * Returns the QMdiSubWindow for a specific ModelWidget.
 * \param pModelWidget
 * \return
 */
QMdiSubWindow* ModelWidgetContainer::getMdiSubWindow(ModelWidget *pModelWidget)
{
  if (subWindowList(QMdiArea::ActivationHistoryOrder).size() == 0) {
    return 0;
  }
  QList<QMdiSubWindow*> mdiSubWindowsList = subWindowList(QMdiArea::ActivationHistoryOrder);
  foreach (QMdiSubWindow *pMdiSubWindow, mdiSubWindowsList) {
    if (pMdiSubWindow->widget() == pModelWidget) {
      return pMdiSubWindow;
    }
  }
  return 0;
}

bool ModelWidgetContainer::eventFilter(QObject *object, QEvent *event)
{
  /* Ticket:4164
   * Open the file passed as an argument to OSX.
   * QFileOpenEvent is only available in OSX.
   */
  if (event->type() == QEvent::FileOpen && qobject_cast<QApplication*>(object)) {
    QFileOpenEvent *pFileOpenEvent = static_cast<QFileOpenEvent*>(event);
    if (!pFileOpenEvent->file().isEmpty()) {
      // if path is relative make it absolute
      QFileInfo fileInfo (pFileOpenEvent->file());
      QString fileName = pFileOpenEvent->file();
      if (fileInfo.isRelative()) {
        fileName = QString("%1/%2").arg(QDir::currentPath()).arg(fileName);
      }
      fileName = fileName.replace("\\", "/");
      if (QFile::exists(fileName)) {
        MainWindow::instance()->getLibraryWidget()->openFile(fileName);
      }
    }
  }
  if (!object || isHidden() || qApp->activeWindow() != MainWindow::instance()) {
    return QMdiArea::eventFilter(object, event);
  }
  /* See ticket #6162 and #6248
   * We can have syntactically incorrect code in the current model so following actions should validate the text,
   * If MainWindow shortcut for menu actions are used then we should try to validate text since we can create a new model from there.
   * If context menu is used on LibraryTreeView to save a model other than the current model.
   * If QMenuBar is used with mouse or keyboard/shortcut
   * If QToolBar QToolButton is used with mouse. See issue #7389.
   * If users switches between model using the tab bar.
   * If focus in called for DocumentationViewer
   */
  /* Don't check LibraryTreeView focus since now OMEdit supports drag and drop of classnames on text view See ticket:5128
   * The user is expected to click on LibraryTreeView and drag items on the working text view which might be invalid.
   * So we don't want to validate text in that case. For OMSimualtor models we allow LibraryTreeView focus in.
   */
  bool shouldValidateText = false;
  if (event->type() == QEvent::Shortcut && qobject_cast<QAction*>(object) && object->parent() && qobject_cast<MainWindow*>(object->parent())) {
    QAction *pAction = qobject_cast<QAction*>(object);
    if (pAction->shortcut() != QKeySequence("Ctrl+q")) {
      shouldValidateText = true;
    }
  } else if (event->type() == QEvent::MouseButtonPress && object->parent() && qobject_cast<LibraryTreeView*>(object->parent())) {
    shouldValidateText = true;
  } else if ((event->type() == QEvent::MouseButtonPress && qobject_cast<QMenuBar*>(object)) ||
             (event->type() == QEvent::MouseButtonPress && qobject_cast<QToolButton*>(object)) ||
             (event->type() == QEvent::Shortcut && qobject_cast<QMenuBar*>(object)) ||
             (event->type() == QEvent::MouseButtonPress && qobject_cast<QTabBar*>(object)) ||
             (event->type() == QEvent::FocusIn && qobject_cast<DocumentationViewer*>(object))
             ) {
    shouldValidateText = true;
  } else if (event->type() == QEvent::FocusIn && qobject_cast<LibraryTreeView*>(object)) {
    ModelWidget *pCurrentModelWidget = getCurrentModelWidget();
    if (pCurrentModelWidget && pCurrentModelWidget->getLibraryTreeItem() && pCurrentModelWidget->getLibraryTreeItem()->isSSP()) {
      shouldValidateText = true;
    }
  }

  if (shouldValidateText) {
    /* if Model text is changed manually by user then validate it. */
    if (!validateText()) {
      return true;
    }
  }
  // Global key events with Ctrl modifier.
  if (event->type() == QEvent::KeyPress || event->type() == QEvent::KeyRelease) {
    if (subWindowList(QMdiArea::ActivationHistoryOrder).size() > 0) {
      QKeyEvent *keyEvent = static_cast<QKeyEvent*>(event);
      // Ingore key events without a Ctrl modifier (except for press/release on the modifier itself).
#ifdef Q_OS_MACOS
      if (!(keyEvent->modifiers() & Qt::AltModifier) && keyEvent->key() != Qt::Key_Alt) {
#else
      if (!(keyEvent->modifiers() & Qt::ControlModifier) && keyEvent->key() != Qt::Key_Control) {
#endif
        return QMdiArea::eventFilter(object, event);
      }
      // check key press
      const bool keyPress = (event->type() == QEvent::KeyPress) ? true : false;
      ModelWidget *pCurrentModelWidget = getCurrentModelWidget();
      switch (keyEvent->key()) {
#ifdef Q_OS_MACOS
        case Qt::Key_Alt:
#else
        case Qt::Key_Control:
#endif
          if (keyPress) {
            // add items to mpRecentModelsList to show in mpModelSwitcherDialog
            mpRecentModelsList->clear();
            QList<QMdiSubWindow*> subWindowsList = subWindowList(QMdiArea::ActivationHistoryOrder);
            for (int i = subWindowsList.size() - 1 ; i >= 0 ; i--) {
              ModelWidget *pModelWidget = qobject_cast<ModelWidget*>(subWindowsList.at(i)->widget());
              if (pModelWidget && pModelWidget->getLibraryTreeItem()) {
                QListWidgetItem *listItem = new QListWidgetItem(mpRecentModelsList);
                if (pModelWidget->getLibraryTreeItem()->isModelica()) {
                  listItem->setText(pModelWidget->getLibraryTreeItem()->getNameStructure());
                } else {
                  listItem->setText(pModelWidget->getLibraryTreeItem()->getName());
                }
                listItem->setData(Qt::UserRole, pModelWidget->getLibraryTreeItem()->getNameStructure());
              }
            }
          } else {
            if (!mpRecentModelsList->selectedItems().isEmpty()) {
              if (!openRecentModelWidget(mpRecentModelsList->selectedItems().at(0))) {
                return true;
              }
            }
            mpModelSwitcherDialog->hide();
          }
          break;
        case Qt::Key_1: // Ctrl+1 switches to icon view
          if (pCurrentModelWidget && pCurrentModelWidget->getIconGraphicsView()) {
            pCurrentModelWidget->getIconViewToolButton()->setChecked(true);
          }
          return true;
        case Qt::Key_2: // Ctrl+2 switches to diagram view
          if (pCurrentModelWidget && pCurrentModelWidget->getDiagramGraphicsView()) {
            pCurrentModelWidget->getDiagramViewToolButton()->setChecked(true);
          }
          return true;
        case Qt::Key_3: // Ctrl+3 switches to text view
          if (pCurrentModelWidget && pCurrentModelWidget->getEditor()) {
            pCurrentModelWidget->getTextViewToolButton()->setChecked(true);
          }
          return true;
        case Qt::Key_4: // Ctrl+4 shows the documentation view
          if (pCurrentModelWidget && pCurrentModelWidget->getLibraryTreeItem()->isModelica()) {
            pCurrentModelWidget->showDocumentationView();
          }
          return true;
        case Qt::Key_Tab:
        case Qt::Key_Backtab:
          if (keyPress) {
            if (keyEvent->key() == Qt::Key_Tab) {
              changeRecentModelsListSelection(true);
            } else {
              changeRecentModelsListSelection(false);
            }
          }
          return true;
#ifndef QT_NO_RUBBERBAND
        case Qt::Key_Escape:
          mpModelSwitcherDialog->hide();
          break;
#endif
        default:
          break;
      }
      return QMdiArea::eventFilter(object, event);
    }
  }
  return QMdiArea::eventFilter(object, event);
}

void ModelWidgetContainer::changeRecentModelsListSelection(bool moveDown)
{
  mpModelSwitcherDialog->show();
  mpRecentModelsList->setFocus();
  int count = mpRecentModelsList->count();
  if (count < 1) {
    return;
  }
  int currentRow = mpRecentModelsList->currentRow();
  if (moveDown) {
    if (currentRow < count - 1) {
      mpRecentModelsList->setCurrentRow(currentRow + 1);
    } else {
      mpRecentModelsList->setCurrentRow(0);
    }
  } else if (!moveDown) {
    if (currentRow == 0) {
      mpRecentModelsList->setCurrentRow(count - 1);
    } else {
      mpRecentModelsList->setCurrentRow(currentRow - 1);
    }
  }
}

/*!
 * \brief ModelWidgetContainer::validateText
 * Validates the text of the current ModelWidget editor.
 * \return Returns true if validation is successful otherwise return false.
 */
bool ModelWidgetContainer::validateText()
{
  ModelWidget *pModelWidget = getCurrentModelWidget();
  if (pModelWidget && pModelWidget->getLibraryTreeItem()) {
    LibraryTreeItem *pLibraryTreeItem = pModelWidget->getLibraryTreeItem();
    return pModelWidget->validateText(&pLibraryTreeItem);
  }
  return true;
}

/*!
 * \brief collectSelectedElements
 * Collect the selected elements.
 * \param pGraphicsView
 * \param pSelectedItemsList
 */
void collectSelectedElements(GraphicsView *pGraphicsView, QStringList *pSelectedItemsList)
{
  QList<QGraphicsItem*> selectedItems = pGraphicsView->scene()->selectedItems();
  for (int i = 0 ; i < selectedItems.size() ; i++) {
    Element *pElement = dynamic_cast<Element*>(selectedItems.at(i));
    if (pElement && pElement->isSelected()) {
      pSelectedItemsList->append(pElement->getName());
    }
  }
}

/*!
 * \brief ModelWidgetContainer::getOpenedModelWidgetsAndSelectedElementsOfClass
 * Creates the list of opened ModelWidgets and its selected icon and diagram view elements.
 * \param pLibraryTreeItem
 * \param pOpenedModelWidgetsAndSelectedElements
 */
void ModelWidgetContainer::getOpenedModelWidgetsAndSelectedElementsOfClass(LibraryTreeItem *pLibraryTreeItem,
                                                                           QHash<QString, QPair<QStringList, QStringList> > *pOpenedModelWidgetsAndSelectedElements)
{
  QList<QMdiSubWindow*> subWindowsList = subWindowList(QMdiArea::StackingOrder);
  foreach (QMdiSubWindow *pSubWindow, subWindowsList) {
    ModelWidget *pModelWidget = qobject_cast<ModelWidget*>(pSubWindow->widget());
    if (pModelWidget && pModelWidget->getLibraryTreeItem()) {
      LibraryTreeItem *pParentLibraryTreeItem = pModelWidget->getLibraryTreeItem()->parent();
      bool isChild = false;

      while (pParentLibraryTreeItem) {
        if (pParentLibraryTreeItem == pLibraryTreeItem) {
          isChild = true;
          break;
        }
        pParentLibraryTreeItem = pParentLibraryTreeItem->parent();
      }

      if (isChild) {
        QStringList iconSelectedItemsList, diagramSelectedItemsList;
        // icon view selected elements
        if (pModelWidget->getIconGraphicsView()) {
          collectSelectedElements(pModelWidget->getIconGraphicsView(), &iconSelectedItemsList);
        }
        // diagram view selected elements
        if (pModelWidget && pModelWidget->getDiagramGraphicsView()) {
          collectSelectedElements(pModelWidget->getDiagramGraphicsView(), &diagramSelectedItemsList);
        }
        pOpenedModelWidgetsAndSelectedElements->insert(pModelWidget->getLibraryTreeItem()->getNameStructure(), qMakePair(iconSelectedItemsList, diagramSelectedItemsList));
      }
    }
  }
}

/*!
 * \brief selectElements
 * Selects the elements.
 * \param pGraphicsView
 * \param selectedItemsList
 */
void selectElements(GraphicsView *pGraphicsView, QStringList selectedItemsList)
{
  foreach (QString selectedItem, selectedItemsList) {
    Element *pElement = pGraphicsView->getElementObject(selectedItem);
    if (pElement) {
      pElement->setSelected(true);
    }
  }
}

/*!
 * \brief ModelWidgetContainer::openModelWidgetsAndSelectElement
 * Opens the ModelWidgets and select elements in icon and diagram view.
 * \param closedModelWidgetsAndSelectedElements
 */
void ModelWidgetContainer::openModelWidgetsAndSelectElement(QHash<QString, QPair<QStringList, QStringList> > closedModelWidgetsAndSelectedElements, bool skipSelection)
{
  LibraryTreeModel *pLibraryTreeModel = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel();
  QHash<QString, QPair<QStringList, QStringList> >::const_iterator iterator = closedModelWidgetsAndSelectedElements.constBegin();
  while (iterator != closedModelWidgetsAndSelectedElements.constEnd()) {
    LibraryTreeItem *pLibraryTreeItem = pLibraryTreeModel->findLibraryTreeItem(iterator.key());
    if (pLibraryTreeItem) {
      pLibraryTreeModel->showModelWidget(pLibraryTreeItem);
      if (pLibraryTreeItem->getModelWidget() && !skipSelection) {
        // select icon view Elements
        if (pLibraryTreeItem->getModelWidget()->getIconGraphicsView()) {
          selectElements(pLibraryTreeItem->getModelWidget()->getIconGraphicsView(), iterator.value().first);
        }
        // select diagram view Elements
        if (pLibraryTreeItem->getModelWidget()->getDiagramGraphicsView()) {
          selectElements(pLibraryTreeItem->getModelWidget()->getDiagramGraphicsView(), iterator.value().second);
        }
      }
    }
    ++iterator;
  }
}

/*!
 * \brief ModelWidgetContainer::loadPreviousViewType
 * Opens the ModelWidget using the previous view type used by user.
 * \param pModelWidget
 */
void ModelWidgetContainer::loadPreviousViewType(ModelWidget *pModelWidget)
{
  if (pModelWidget->getLibraryTreeItem()->isModelica()) {
    switch (pModelWidget->getModelWidgetContainer()->getPreviousViewType()) {
      case StringHandler::Icon:
        pModelWidget->getIconViewToolButton()->setChecked(true);
        break;
      case StringHandler::ModelicaText:
        pModelWidget->getTextViewToolButton()->setChecked(true);
        break;
      case StringHandler::Diagram:
      default:
        pModelWidget->getDiagramViewToolButton()->setChecked(true);
        break;
    }
  } else if (pModelWidget->getLibraryTreeItem()->isText()) {
    pModelWidget->getTextViewToolButton()->setChecked(true);
  } else {
    qDebug() << "ModelWidgetContainer::loadPreviousViewType() should never be reached.";
  }
}

/*!
 * \brief ModelWidgetContainer::openRecentModelWidget
 * Slot activated when mpRecentModelsList itemClicked SIGNAL is raised.\n
 * Before switching to new ModelWidget try to update the class contents if user has changed anything.
 * \param pListWidgetItem
 */
bool ModelWidgetContainer::openRecentModelWidget(QListWidgetItem *pListWidgetItem)
{
  /* if Model text is changed manually by user then validate it before opening recent ModelWidget. */
  if (!validateText()) {
    return false;
  }
  LibraryTreeItem *pLibraryTreeItem = MainWindow::instance()->getLibraryWidget()->getLibraryTreeModel()->findLibraryTreeItem(pListWidgetItem->data(Qt::UserRole).toString());
  if (!pLibraryTreeItem) {
    return false;
  }
  addModelWidget(pLibraryTreeItem->getModelWidget(), false);
  return true;
}

/*!
 * \brief ModelWidgetContainer::currentModelWidgetChanged
 * Updates the toolbar and menus items depending on what kind of ModelWidget is activated.
 * \param pSubWindow
 */
void ModelWidgetContainer::currentModelWidgetChanged(QMdiSubWindow *pSubWindow)
{
  bool enabled = false;
  bool zoomEnabled = false;
  bool modelica = false;
  bool oms = false;
  bool plottingDiagram = false;
  bool omsModel = false;
  bool omsSystem = false;
  bool omsSubmodel = false;
  bool omsConnector = false;
  bool iconGraphicsView = false;
  bool diagramGraphicsView = false;
  bool textView = false;
  ModelWidget *pModelWidget = 0;
  LibraryTreeItem *pLibraryTreeItem = 0;
  if (pSubWindow) {
    enabled = true;
    zoomEnabled = true;
    pModelWidget = qobject_cast<ModelWidget*>(pSubWindow->widget());
    pLibraryTreeItem = pModelWidget->getLibraryTreeItem();
    iconGraphicsView = pModelWidget->getIconViewToolButton()->isChecked();
    diagramGraphicsView = pModelWidget->getDiagramViewToolButton()->isChecked();
    textView = pModelWidget->getTextViewToolButton()->isChecked();
    if (pLibraryTreeItem->isModelica()) {
      modelica = true;
    } else if (pLibraryTreeItem->isSSP()) {
      oms = true;
      omsModel = pLibraryTreeItem->isTopLevel() ? true : false;
      omsSystem = false;
      omsSubmodel = false;
      omsConnector = false;
      if (pLibraryTreeItem->isSystemElement()) {
        omsSystem = true;
      } else if (pLibraryTreeItem->isComponentElement()) {
        omsSubmodel = true;
      }
      if (pLibraryTreeItem->getOMSModelConnector()) {
        omsConnector = true;
      }
    }
  } else if (MainWindow::instance()->isPlottingPerspectiveActive() && MainWindow::instance()->getPlotWindowContainer()->currentSubWindow()
             && MainWindow::instance()->getPlotWindowContainer()->isDiagramWindow(MainWindow::instance()->getPlotWindowContainer()->currentSubWindow()->widget())) {
    zoomEnabled = true;
    plottingDiagram = true;
  }
  updatePositionLabel(pModelWidget);
  // update the actions of the menu and toolbars
  MainWindow::instance()->getSaveAction()->setEnabled(enabled);
  MainWindow::instance()->getSaveAsAction()->setEnabled(enabled && pLibraryTreeItem && pLibraryTreeItem->isTopLevel());
  //  MainWindow::instance()->getSaveAllAction()->setEnabled(enabled);
  MainWindow::instance()->getSaveTotalAction()->setEnabled(enabled && modelica);
  MainWindow::instance()->getShowGridLinesAction()->setEnabled(enabled && (modelica || oms) && !textView && !pModelWidget->getLibraryTreeItem()->isSystemLibrary() && !pModelWidget->isElementMode());
  MainWindow::instance()->getResetZoomAction()->setEnabled(zoomEnabled && (modelica || oms || plottingDiagram));
  MainWindow::instance()->getZoomInAction()->setEnabled(zoomEnabled && (modelica || oms || plottingDiagram));
  MainWindow::instance()->getZoomOutAction()->setEnabled(zoomEnabled && (modelica || oms || plottingDiagram));
  MainWindow::instance()->getFitToDiagramAction()->setEnabled(zoomEnabled && (modelica));
  MainWindow::instance()->getLineShapeAction()->setEnabled(enabled && modelica && !textView);
  MainWindow::instance()->getPolygonShapeAction()->setEnabled(enabled && modelica && !textView);
  MainWindow::instance()->getRectangleShapeAction()->setEnabled(enabled && modelica && !textView);
  MainWindow::instance()->getEllipseShapeAction()->setEnabled(enabled && modelica && !textView);
  MainWindow::instance()->getTextShapeAction()->setEnabled(enabled && modelica && !textView);
  MainWindow::instance()->getBitmapShapeAction()->setEnabled(enabled && modelica && !textView);
  MainWindow::instance()->getConnectModeAction()->setEnabled(enabled && (modelica || (oms && !(omsSubmodel || omsConnector))) && !textView);
  MainWindow::instance()->getTransitionModeAction()->setEnabled(enabled && (modelica) && !textView);
  MainWindow::instance()->getSimulateModelAction()->setEnabled(enabled && ((modelica && pLibraryTreeItem->isSimulationAllowed()) || (oms)));
  MainWindow::instance()->getSimulateWithTransformationalDebuggerAction()->setEnabled(enabled && modelica && pLibraryTreeItem->isSimulationAllowed());
  MainWindow::instance()->getSimulateWithAlgorithmicDebuggerAction()->setEnabled(enabled && modelica && pLibraryTreeItem->isSimulationAllowed());
#if !defined(WITHOUT_ANIMATION)
  MainWindow::instance()->getSimulateWithAnimationAction()->setEnabled(enabled && modelica && pLibraryTreeItem->isSimulationAllowed());
#endif
  MainWindow::instance()->getSimulateModelInteractiveAction()->setEnabled(enabled && oms);
  MainWindow::instance()->getSimulationSetupAction()->setEnabled(enabled && ((modelica && pLibraryTreeItem->isSimulationAllowed()) || (oms)));
  MainWindow::instance()->getCalculateDataReconciliationAction()->setEnabled(enabled && modelica && pLibraryTreeItem->isSimulationAllowed());
  bool accessAnnotation = false;
  if (pLibraryTreeItem && (pLibraryTreeItem->getAccess() >= LibraryTreeItem::packageText
                           || ((pLibraryTreeItem->getAccess() == LibraryTreeItem::nonPackageText
                                || pLibraryTreeItem->getAccess() == LibraryTreeItem::nonPackageDuplicate)
                               && pLibraryTreeItem->getRestriction() != StringHandler::Package))) {
    accessAnnotation = true;
  }
  MainWindow::instance()->getInstantiateModelAction()->setEnabled(enabled && modelica && accessAnnotation);
  MainWindow::instance()->getCheckModelAction()->setEnabled(enabled && modelica);
  MainWindow::instance()->getCheckAllModelsAction()->setEnabled(enabled && modelica);
  MainWindow::instance()->getExportToClipboardAction()->setEnabled((enabled && (modelica || oms)) || plottingDiagram);
  MainWindow::instance()->getExportAsImageAction()->setEnabled((enabled && (modelica || oms)) || plottingDiagram);
  MainWindow::instance()->getExportFMUAction()->setEnabled(enabled && modelica);
  MainWindow::instance()->getExportFMUWithSetupAction()->setEnabled(enabled && modelica);
  bool packageSaveAsFolder = (enabled && pLibraryTreeItem && pLibraryTreeItem->isTopLevel()
                              && pLibraryTreeItem->getRestriction() == StringHandler::Package
                              && pLibraryTreeItem->isSaveFolderStructure());
  MainWindow::instance()->getExportReadonlyPackageAction()->setEnabled(packageSaveAsFolder && enabled && modelica);
  MainWindow::instance()->getExportEncryptedPackageAction()->setEnabled(packageSaveAsFolder && enabled && modelica);
  MainWindow::instance()->getExportFigaroAction()->setEnabled(enabled && modelica);
  MainWindow::instance()->getExportToOMNotebookAction()->setEnabled(enabled && modelica);
  MainWindow::instance()->getAddSystemAction()->setEnabled(enabled && !iconGraphicsView && !textView && (omsModel || (omsSystem)));
  MainWindow::instance()->getAddOrEditIconAction()->setEnabled(enabled && !diagramGraphicsView && !textView && (omsSystem || omsSubmodel));
  MainWindow::instance()->getDeleteIconAction()->setEnabled(enabled && !diagramGraphicsView && !textView && (omsSystem || omsSubmodel));
  MainWindow::instance()->getAddConnectorAction()->setEnabled(enabled && !textView && omsSystem);
  MainWindow::instance()->getAddSubModelAction()->setEnabled(enabled && !iconGraphicsView && !textView && omsSystem);
  /* disable the save actions if class is a system library class. */
  if (pModelWidget) {
    if (pModelWidget->getLibraryTreeItem()->isSystemLibrary()) {
      MainWindow::instance()->getSaveAction()->setEnabled(false);
      MainWindow::instance()->getSaveAsAction()->setEnabled(false);
      MainWindow::instance()->getSaveAllAction()->setEnabled(false);
    }
    // update the Undo/Redo actions
    pModelWidget->updateUndoRedoActions();
    // We always hide DiagramGraphicsView here and then show it depending on the view type. See issue #14101.
    if (pModelWidget->getDiagramGraphicsView()) {
      pModelWidget->getDiagramGraphicsView()->hide();
    }
    // set the focus when ModelWidget is changed so that the keyboard shortcuts can work e.g., ctrl+v
    if (pModelWidget->getIconGraphicsView() && pModelWidget->getIconGraphicsView()->isVisible()) {
      pModelWidget->getIconGraphicsView()->setFocus(Qt::ActiveWindowFocusReason);
    } else if (pModelWidget->getEditor() && pModelWidget->getEditor()->isVisible()) {
      pModelWidget->getEditor()->getPlainTextEdit()->setFocus(Qt::ActiveWindowFocusReason);
    } else if (pModelWidget->getDiagramGraphicsView()) {
      pModelWidget->getDiagramGraphicsView()->show();
      pModelWidget->getDiagramGraphicsView()->setFocus(Qt::ActiveWindowFocusReason);
    }
  } else {
    MainWindow::instance()->getUndoAction()->setEnabled(false);
    MainWindow::instance()->getRedoAction()->setEnabled(false);
  }
  /* ticket:5441 OMEdit toolbars
   * Show the relevant toolbars if we are in a Modeling perspective
   */
  if (MainWindow::instance()->isModelingPerspectiveActive()) {
    MainWindow::instance()->showModelingPerspectiveToolBars(pModelWidget);
  } else if (MainWindow::instance()->isDebuggingPerspectiveActive()) {
    MainWindow::instance()->showDebuggingPerspectiveToolBars(pModelWidget);
  }
  if (!pSubWindow || mpLastActiveSubWindow == pSubWindow) {
    // Clear Element Browser when no ModelWidget is opened
    if (subWindowList().isEmpty()) {
      MainWindow::instance()->getElementWidget()->getElementTreeModel()->removeElements();
    }
    return;
  }
  mpLastActiveSubWindow = pSubWindow;
  // record the navigation point when a different model widget is shown so the back/forward navigation can restore it.
  if (pModelWidget) {
    StringHandler::ViewType viewType = StringHandler::Diagram;
    if (iconGraphicsView) {
      viewType = StringHandler::Icon;
    } else if (textView) {
      viewType = StringHandler::ModelicaText;
    }
    NavigationManager::instance()->recordNavigationPoint(pModelWidget, viewType);
  }
  // update the model if its require update flag is set.
  // reDrawModelWidget updates the documentation and element browser so only try to update them in the else
  if (pModelWidget && pModelWidget->requiresUpdate()) {
    pModelWidget->setRequiresUpdate(false);
    pModelWidget->reDrawModelWidget(pModelWidget->createModelInfo());
  } else {
    /* ticket:4983 Update the documentation browser when a new ModelWidget is selected.
     * Provided that the Documentation Browser is already visible.
     */
    if (pModelWidget && pModelWidget->getLibraryTreeItem() && MainWindow::instance()->getDocumentationDockWidget()->isVisible()) {
      MainWindow::instance()->getDocumentationWidget()->showDocumentation(pModelWidget->getLibraryTreeItem());
    }
    // Update Element Browser
    if (pModelWidget && pModelWidget->getLibraryTreeItem()) {
      MainWindow::instance()->getElementWidget()->getElementTreeModel()->addElements(pModelWidget->getModelInstance());
      MainWindow::instance()->getElementWidget()->selectDeselectElementItem("", false);
    }
  }
  // Update the LibraryTreeView to mark the active model
  MainWindow::instance()->getLibraryWidget()->getLibraryTreeView()->viewport()->update();
  if (OptionsDialog::instance()->getGeneralSettingsPage()->getSynchronizeWithModelWidgetCheckBox()->isChecked()) {
    MainWindow::instance()->getLibraryWidget()->scrollToActiveLibraryTreeItem();
  }
}

/*!
 * \brief ModelWidgetContainer::saveModelWidget
 * Saves a model.
 */
void ModelWidgetContainer::saveModelWidget()
{
  ModelWidget *pModelWidget = getCurrentModelWidget();
  // if pModelWidget = 0
  if (!pModelWidget) {
    QMessageBox::information(this, QString("%1 - %2").arg(Helper::applicationName, Helper::information),
                             GUIMessages::getMessage(GUIMessages::NO_MODELICA_CLASS_OPEN).arg(tr("saving")), QMessageBox::Ok);
    return;
  }
  LibraryTreeItem *pLibraryTreeItem = pModelWidget->getLibraryTreeItem();
  MainWindow::instance()->getLibraryWidget()->saveLibraryTreeItem(pLibraryTreeItem);
}

/*!
 * \brief ModelWidgetContainer::saveAsModelWidget
 * Save a copy of the model in a new file.
 */
void ModelWidgetContainer::saveAsModelWidget()
{
  ModelWidget *pModelWidget = getCurrentModelWidget();
  // if pModelWidget = 0
  if (!pModelWidget) {
    QMessageBox::information(this, QString("%1 - %2").arg(Helper::applicationName, Helper::information),
                             GUIMessages::getMessage(GUIMessages::NO_MODELICA_CLASS_OPEN).arg(tr("save as")), QMessageBox::Ok);
    return;
  }
  LibraryTreeItem *pLibraryTreeItem = pModelWidget->getLibraryTreeItem();
  MainWindow::instance()->getLibraryWidget()->saveAsLibraryTreeItem(pLibraryTreeItem);
}

/*!
 * \brief ModelWidgetContainer::saveTotalModelWidget
 * Saves a model as total file.
 */
void ModelWidgetContainer::saveTotalModelWidget()
{
  ModelWidget *pModelWidget = getCurrentModelWidget();
  // if pModelWidget = 0
  if (!pModelWidget) {
    QMessageBox::information(this, QString(Helper::applicationName).append(" - ").append(Helper::information),
                             GUIMessages::getMessage(GUIMessages::NO_MODELICA_CLASS_OPEN).arg(tr("saving")), QMessageBox::Ok);
    return;
  }
  LibraryTreeItem *pLibraryTreeItem = pModelWidget->getLibraryTreeItem();
  MainWindow::instance()->getLibraryWidget()->saveTotalLibraryTreeItem(pLibraryTreeItem);
}

/*!
 * \brief ModelWidgetContainer::printModel
 * Slot activated when MainWindow::mpPrintModelAction triggered SIGNAL is raised.
 * Prints the model Icon/Diagram/Text depending on which one is visible.
 */
void ModelWidgetContainer::printModel()
{
#ifndef QT_NO_PRINTER
  if (ModelWidget *pModelWidget = getCurrentModelWidget()) {
    QPrinter printer(QPrinter::ScreenResolution);
    QPrintDialog *pPrintDialog = new QPrintDialog(&printer);

    // print the text of the model if it is visible
    if (pModelWidget->getEditor()->isVisible()) {
      ModelicaEditor *pModelicaEditor = dynamic_cast<ModelicaEditor*>(pModelWidget->getEditor());
      // set print options if text is selected
      if (pModelicaEditor->getPlainTextEdit()->textCursor().hasSelection()) {
        pPrintDialog->setOption(QAbstractPrintDialog::PrintSelection);
      }
      // open print dialog
      if (pPrintDialog->exec() == QDialog::Accepted) {
        pModelicaEditor->getPlainTextEdit()->print(&printer);
      }
    } else {
      // print the model Diagram/Icon
      GraphicsView *pGraphicsView = 0;
      if (pModelWidget->getIconGraphicsView()->isVisible()) {
        pGraphicsView = pModelWidget->getIconGraphicsView();
      } else {
        pGraphicsView = pModelWidget->getDiagramGraphicsView();
      }
      // hide the background of the view for printing
      bool oldSkipDrawBackground = pGraphicsView->mSkipBackground;
      pGraphicsView->mSkipBackground = true;
      // open print dialog
      if (pPrintDialog->exec() == QDialog::Accepted) {
        QPainter painter(&printer);
        painter.setRenderHints(QPainter::Antialiasing | QPainter::SmoothPixmapTransform);
        pGraphicsView->render(&painter);
        painter.end();
      }
      pGraphicsView->mSkipBackground = oldSkipDrawBackground;
    }
    delete pPrintDialog;
  }
#endif
}

/*!
 * \brief ModelWidgetContainer::fitToDiagram
 * Fits the active ModelWidget to its diagram.
 */
void ModelWidgetContainer::fitToDiagram()
{
  ModelWidget *pModelWidget = getCurrentModelWidget();
  if (pModelWidget) {
    // show the progressbar and set the message in status bar
    MainWindow::instance()->getProgressBar()->setRange(0, 0);
    MainWindow::instance()->showProgressBar();
    MainWindow::instance()->getStatusBar()->showMessage(tr("Adapting extent to diagram"));
    GraphicsView *pGraphicsView;
    if (pModelWidget->getIconGraphicsView()->isVisible()) {
      pGraphicsView = pModelWidget->getIconGraphicsView();
    } else {
      pGraphicsView = pModelWidget->getDiagramGraphicsView();
    }
    QRect diagramRect = pGraphicsView->itemsBoundingRect().toAlignedRect();
    diagramRect = pGraphicsView->mapToScene(diagramRect).boundingRect().toRect();
    // invert the rectangle as the drawing area has scale(1.0, -1.0);
    const int top = diagramRect.top();
    diagramRect.setTop(diagramRect.bottom());
    diagramRect.setBottom(top);
    // Make the extent values interval of 10 based on grid size
    const int xInterval = qRound(pGraphicsView->mMergedCoordinateSystem.getHorizontalGridStep()) * 10;
    const int yInterval = qRound(pGraphicsView->mMergedCoordinateSystem.getVerticalGridStep()) * 10;
    const int left = qRound((double)diagramRect.left() / xInterval) * xInterval;
    const int bottom = qRound((double)diagramRect.bottom() / yInterval) * yInterval;
    const int right = qRound((double)diagramRect.right() / xInterval) * xInterval;
    const int top_ = qRound((double)diagramRect.top() / yInterval) * yInterval;
    QRectF adaptedRect(left, bottom, qAbs(left - right), qAbs(bottom - top_));
    // For read-only system libraries we just set the zoom and for writeable models we modify the extent.
    if (pModelWidget->getLibraryTreeItem()->isSystemLibrary() || pModelWidget->isElementMode()) {
      pGraphicsView->setIsCustomScale(true);
      pGraphicsView->fitInView(diagramRect, Qt::KeepAspectRatio);
    } else {
      // avoid putting unnecessary commands on the stack
      if (adaptedRect.width() != 0 && adaptedRect.height() != 0 && adaptedRect != pGraphicsView->mMergedCoordinateSystem.getExtentRectangle()) {
        // CoordinateSystem
        ModelInstance::CoordinateSystem oldCoordinateSystem = pGraphicsView->mCoordinateSystem;
        // version
        QString oldVersion = pModelWidget->getLibraryTreeItem()->mClassInformation.version;
        // uses annotation
        OMCProxy *pOMCProxy = MainWindow::instance()->getOMCProxy();
        QList<QList<QString> > usesAnnotation = pOMCProxy->getUses(pModelWidget->getLibraryTreeItem()->getNameStructure());
        QStringList oldUsesAnnotation;
        for (int i = 0 ; i < usesAnnotation.size() ; i++) {
          oldUsesAnnotation.append(QString("%1(version=\"%2\")").arg(usesAnnotation.at(i).at(0)).arg(usesAnnotation.at(i).at(1)));
        }
        QString oldUsesAnnotationString = QString("annotate=$annotation(uses(%1))").arg(oldUsesAnnotation.join(","));
        // construct a new CoordinateSystem
        ModelInstance::CoordinateSystem newCoordinateSystem = oldCoordinateSystem;
        QVector<QPointF> extent;
        extent.append(QPointF(adaptedRect.left(), adaptedRect.bottom()));
        extent.append(QPointF(adaptedRect.right(), adaptedRect.top()));
        newCoordinateSystem.setExtent(extent);
        // push the CoordinateSystem change to undo stack
        UpdateCoordinateSystemCommand *pUpdateCoordinateSystemCommand = new UpdateCoordinateSystemCommand(pGraphicsView, oldCoordinateSystem, newCoordinateSystem, false,
                                                                                                          oldVersion, oldVersion, oldUsesAnnotationString,
                                                                                                          oldUsesAnnotationString);
        pModelWidget->getUndoStack()->push(pUpdateCoordinateSystemCommand);
        pModelWidget->updateModelText();
      }
    }
    // hide the progressbar and clear the message in status bar
    MainWindow::instance()->getStatusBar()->clearMessage();
    MainWindow::instance()->hideProgressBar();
  } else {
    MessagesWidget::instance()->addGUIMessage(MessageItem(MessageItem::Modelica, GUIMessages::getMessage(GUIMessages::NO_MODELICA_CLASS_OPEN)
                                                          .arg(tr("adapting extent to diagram")), Helper::scriptingKind, Helper::notificationLevel));
  }
}

/*!
 * \brief ModelWidgetContainer::addSystem
 * Opens the AddSystemDialog
 */
void ModelWidgetContainer::addSystem()
{
  ModelWidget *pModelWidget = getCurrentModelWidget();
  if (pModelWidget && pModelWidget->getDiagramGraphicsView()) {
    AddSystemDialog *pAddSystemDialog = new AddSystemDialog(pModelWidget->getDiagramGraphicsView());
    pAddSystemDialog->exec();
  }
}

/*!
 * \brief ModelWidgetContainer::addOrEditIcon
 * Opens the AddOrEditSubModelIconDialog.
 */
void ModelWidgetContainer::addOrEditIcon()
{
  ModelWidget *pModelWidget = getCurrentModelWidget();
  if (pModelWidget && pModelWidget->getIconGraphicsView()) {
    if (pModelWidget->getIconGraphicsView()->getShapesList().size() > 0) {
      ShapeAnnotation *pShapeAnnotation = pModelWidget->getIconGraphicsView()->getShapesList().at(0);
      if (dynamic_cast<BitmapAnnotation*>(pShapeAnnotation)) { // edit case
        AddOrEditIconDialog *pAddOrEditSubModelIconDialog = new AddOrEditIconDialog(pShapeAnnotation, pModelWidget->getIconGraphicsView());
        pAddOrEditSubModelIconDialog->exec();
      } else { // add case
        AddOrEditIconDialog *pAddOrEditSubModelIconDialog = new AddOrEditIconDialog(0, pModelWidget->getIconGraphicsView());
        pAddOrEditSubModelIconDialog->exec();
      }
    }
  }
}

/*!
 * \brief ModelWidgetContainer::deleteIcon
 * Deletes the icon from OMSimulator system or component.
 */
void ModelWidgetContainer::deleteIcon()
{
  ModelWidget *pModelWidget = getCurrentModelWidget();
  if (pModelWidget && pModelWidget->getIconGraphicsView()) {
    if (pModelWidget->getIconGraphicsView()->getShapesList().size() > 0) {
      ShapeAnnotation *pShapeAnnotation = pModelWidget->getIconGraphicsView()->getShapesList().at(0);
      if (dynamic_cast<BitmapAnnotation*>(pShapeAnnotation)) {
        pModelWidget->addUpdateDeleteOMSElementIcon("");
      }
    }
  }
}

/*!
 * \brief ModelWidgetContainer::addConnector
 * Opens the AddConnectorDialog.
 */
void ModelWidgetContainer::addConnector()
{
  ModelWidget *pModelWidget = getCurrentModelWidget();
  if (pModelWidget) {
    GraphicsView *pGraphicsView = 0;
    if (pModelWidget->getIconGraphicsView() && pModelWidget->getIconGraphicsView()->isVisible()) {
      pGraphicsView = pModelWidget->getIconGraphicsView();
    } else if (pModelWidget->getDiagramGraphicsView() && pModelWidget->getDiagramGraphicsView()->isVisible()) {
      pGraphicsView = pModelWidget->getDiagramGraphicsView();
    }
    AddConnectorDialog *pAddConnectorDialog = new AddConnectorDialog(pGraphicsView);
    pAddConnectorDialog->exec();
  }
}

/*!
 * \brief ModelWidgetContainer::addSubModel
 * Opens the AddFMUDialog.
 */
void ModelWidgetContainer::addSubModel()
{
  ModelWidget *pModelWidget = getCurrentModelWidget();
  if (pModelWidget && pModelWidget->getDiagramGraphicsView()) {
    QString name = "";
    QString path = AddSubModelDialog::browseSubModelPath(&name);
    if (!path.isEmpty()) {
      AddSubModelDialog *pAddFMUDialog = new AddSubModelDialog(pModelWidget->getDiagramGraphicsView(), path, name);
      pAddFMUDialog->exec();
    }
  }
}
